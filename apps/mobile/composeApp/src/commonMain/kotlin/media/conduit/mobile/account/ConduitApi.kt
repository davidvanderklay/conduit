package media.conduit.mobile.account

import io.ktor.client.HttpClient
import io.ktor.client.call.body
import io.ktor.client.statement.HttpResponse
import io.ktor.client.statement.bodyAsText
import io.ktor.client.request.bearerAuth
import io.ktor.client.request.get
import io.ktor.client.request.parameter
import io.ktor.client.request.post
import io.ktor.client.request.patch
import io.ktor.client.request.put
import io.ktor.client.request.delete
import io.ktor.client.request.request
import io.ktor.client.request.setBody
import io.ktor.client.plugins.timeout
import io.ktor.http.ContentType
import io.ktor.http.HttpMethod
import io.ktor.http.HttpStatusCode
import io.ktor.http.contentType
import io.ktor.http.isSuccess
import kotlin.concurrent.Volatile
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.JsonTransformingSerializer
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.int
import kotlinx.serialization.json.intOrNull
import io.ktor.http.encodeURLPathPart
import kotlinx.coroutines.async
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.supervisorScope
import kotlinx.coroutines.withContext
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.merge
import kotlin.time.TimeSource
import media.conduit.mobile.coreValue

@Serializable
data class ServerHealth(val status: String)

@Serializable
data class OidcConfiguration(
    val enabled: Boolean,
    val provider: String? = null,
    val displayName: String? = null,
)

@Serializable
data class AuthenticationConfiguration(
    val needsOwner: Boolean,
    val localRegistration: Boolean,
    val oidc: OidcConfiguration,
    val webUrl: String? = null,
)

@Serializable
data class ProfileSummary(
    val id: String,
    val name: String,
    val isKids: Boolean,
    val usesPrimaryAddons: Boolean = false,
    val avatarColor: String? = null,
    val avatarUrl: String? = null,
    val homeRows: List<HomeRowSetting> = emptyList(),
    /** Null on servers without collections. */
    val collections: List<MediaCollection>? = null,
    /** The profile whose add-ons this one uses, null for its own, or [UNSUPPORTED_ADDON_SOURCE]. */
    val addonSourceProfileId: String? = UNSUPPORTED_ADDON_SOURCE,
    val hasPin: Boolean = false,
    /** Null when the profile opens without a PIN. Changes whenever a PIN that opens it does. */
    val lock: String? = null,
    /** The oldest age the profile may see titles for, null without a limit, or [UNSUPPORTED_RATING_LIMIT]. */
    val ratingLimit: Int? = UNSUPPORTED_RATING_LIMIT,
)

@Serializable
private data class ProfileResponse(val profile: ProfileSummary)

@Serializable
private data class CertificationsRequest(val items: List<RatedTitle>)

@Serializable
private data class CertificationsResponse(val certifications: List<Certification>)

@Serializable
data class HouseholdSummary(
    val id: String,
    val name: String,
    val role: String,
    val profiles: List<ProfileSummary>,
    /** Null when the server has no PINs. */
    val hasParentalPin: Boolean? = null,
)

@Serializable
private data class PinnedHousehold(val profiles: List<ProfileSummary>)

@Serializable
private data class PinResponse(val household: PinnedHousehold)

@Serializable
data class AccountUser(val email: String)

@Serializable
data class BootstrapResponse(
    val households: List<HouseholdSummary>,
    val user: AccountUser? = null,
    /** Whether the server can look things up on TMDB. Everything about TMDB stays hidden when not. */
    val tmdbEnabled: Boolean = false,
    /** Whether collections can have lists from TMDB. */
    val tmdbListsEnabled: Boolean = false,
)

@Serializable
data class AuthenticationMethods(
    val passwordEnabled: Boolean,
    val linkedProviders: List<String> = emptyList(),
    val configuredProvider: String? = null,
    val configuredProviderName: String? = null,
)

@Serializable
data class PasswordModeResponse(val passwordEnabled: Boolean)

@Serializable
data class InstalledAddonSummary(
    val id: String,
    val manifestId: String,
    val manifestUrl: String,
    val manifest: JsonObject,
    val position: Int,
    val enabled: Boolean,
)

@Serializable
data class AddonsResponse(val addons: List<InstalledAddonSummary>)

@Serializable
data class LibraryItemSummary(
    val id: String,
    val type: String,
    val name: String,
    val poster: String? = null,
    val background: String? = null,
    val description: String? = null,
    val releaseInfo: String? = null,
    val runtime: String? = null,
    val updatedAt: String,
)

@Serializable
data class LibraryResponse(val items: List<LibraryItemSummary>)
@Serializable private data class LibraryItemResponse(val item: LibraryItemSummary)

@Serializable
data class ProgressSummary(
    val videoId: String,
    val mediaType: String,
    val mediaId: String,
    val name: String,
    val poster: String? = null,
    val videoTitle: String? = null,
    val season: Int? = null,
    val episode: Int? = null,
    val positionMs: Long,
    val durationMs: Long,
    val watched: Boolean,
    val dismissed: Boolean = false,
    val continueWatching: Boolean = false,
    val playbackSource: PlaybackSource? = null,
    val updatedAt: String,
    val canonicalTitleId: String? = null,
    val canonicalEpisodeKey: String? = null,
    val revision: Long = 0,
)

private val progressRecencyComparator = compareBy<ProgressSummary> { it.updatedAt }
    .thenBy { it.revision }
    .thenBy { it.videoId }

/** Orders progress rows the same way history and Continue Watching present recent activity. */
internal fun progressByRecency(items: Iterable<ProgressSummary>): List<ProgressSummary> =
    items.sortedWith(progressRecencyComparator.reversed())

/** Keeps the newest progress row for each canonical title and orders titles by recent activity. */
internal fun latestProgressByTitle(items: Iterable<ProgressSummary>): List<ProgressSummary> = items
    .groupBy { item -> item.canonicalTitleId ?: "${item.mediaType}\u001f${item.mediaId}" }
    .values
    .mapNotNull { entries -> entries.maxWithOrNull(progressRecencyComparator) }
    .let(::progressByRecency)

@Serializable
data class ProgressResponse(val items: List<ProgressSummary>, val nextOffset: Int? = null)
@Serializable private data class ProgressItemResponse(val item: ProgressSummary? = null)

@Serializable
data class ProgressIdentity(
    val mediaType: String,
    val mediaId: String,
    val canonicalTitleId: String? = null,
    val aliases: List<String> = emptyList(),
    val videoId: String? = null,
    val season: Int? = null,
    val episode: Int? = null,
)

@Serializable
sealed interface ProgressOperation {
    val identity: ProgressIdentity

    @Serializable
    @kotlinx.serialization.SerialName("upsert")
    data class Upsert(
        override val identity: ProgressIdentity,
        val name: String,
        val poster: String? = null,
        val videoTitle: String? = null,
        val positionMs: Long,
        val durationMs: Long,
        val watched: Boolean,
        val playbackSource: PlaybackSource? = null,
        val checkpointSessionId: String,
        val checkpointSequence: Long,
        /** How long this waited to be sent. Set only when it waited, so the server can keep newer progress. */
        val checkpointAgeMs: Long? = null,
    ) : ProgressOperation

    @Serializable
    @kotlinx.serialization.SerialName("dismissTitle")
    data class DismissTitle(override val identity: ProgressIdentity) : ProgressOperation

    @Serializable
    @kotlinx.serialization.SerialName("restoreTitle")
    data class RestoreTitle(override val identity: ProgressIdentity) : ProgressOperation

    @Serializable
    @kotlinx.serialization.SerialName("deleteEpisode")
    data class DeleteEpisode(override val identity: ProgressIdentity) : ProgressOperation

    @Serializable
    @kotlinx.serialization.SerialName("deleteTitle")
    data class DeleteTitle(override val identity: ProgressIdentity) : ProgressOperation
}

@Serializable data class ProgressOperationRequest(val operationId: String, val operation: ProgressOperation)
@Serializable data class ProgressEvent(val revision: Long, val type: String, val payload: JsonObject)
@Serializable data class ProgressOperationResult(
    val accepted: Boolean,
    val reason: String? = null,
    val generation: Long,
    val revision: Long,
    val event: ProgressEvent? = null,
)
@Serializable data class ProgressSnapshotPage(
    val generation: Long,
    val boundary: Long,
    val items: List<ProgressSummary>,
    val nextAfterVideoId: String? = null,
)
@Serializable data class ProgressChangesPage(
    val generation: Long,
    val events: List<ProgressEvent>,
    val nextCursor: Long,
    val hasMore: Boolean,
)

@Serializable
data class ProfileSnapshot(
    val profileId: String,
    val addons: List<InstalledAddonSummary>,
    val library: List<LibraryItemSummary>,
    val progress: List<ProgressSummary>,
    val history: List<ProgressSummary> = emptyList(),
    val continueWatching: List<ProgressSummary> = emptyList(),
    val queue: List<PlaybackQueueItem> = emptyList(),
) {
    @kotlinx.serialization.Transient
    internal val progressIndex = ProgressIndex(progress)
}

/**
 * [ProfileSnapshot.progress] grouped by title, so reading one title's history never scans the rest.
 * The grouping runs on first use. Screens trigger that from a background dispatcher.
 */
internal class ProgressIndex(progress: List<ProgressSummary>) {
    private val byTitle by lazy { progress.groupBy { titleKey(it.mediaType, it.mediaId) } }

    fun forTitle(mediaType: String, mediaId: String): List<ProgressSummary> = byTitle[titleKey(mediaType, mediaId)].orEmpty()
}

internal fun titleKey(mediaType: String, mediaId: String): String = "$mediaType:$mediaId"

@Serializable
data class PlaybackQueueItem(
    val mediaType: String,
    val mediaId: String,
    val videoId: String,
    val name: String,
    val poster: String? = null,
    val artwork: String? = null,
    val videoTitle: String? = null,
    val season: Int? = null,
    val episode: Int? = null,
) {
    val key: String get() = "$mediaType\u0000$mediaId\u0000$videoId"
}

@Serializable
private data class PlaybackQueueResponse(val items: List<PlaybackQueueItem>)

@Serializable
data class WatchPartyMedia(
    val type: String,
    val mediaId: String,
    val videoId: String,
    val title: String,
    val poster: String? = null,
    val videoTitle: String? = null,
    val season: Int? = null,
    val episode: Int? = null,
)

@Serializable
data class WatchPartyMember(val profileId: String, val role: String, val ready: Boolean = false)

@Serializable
data class WatchPartySummary(
    val id: String,
    val mode: String,
    val status: String,
    val hostProfileId: String,
    val isHost: Boolean = false,
    val media: WatchPartyMedia? = null,
    val memberCount: Int,
    val members: List<WatchPartyMember> = emptyList(),
    val createdAt: String,
    val expiresAt: String,
)

@Serializable
data class WatchPartyInvite(val url: String, val expiresAt: String)

@Serializable
data class WatchPartyHandoff(val requestId: String, val expiresAt: String, val url: String)

@Serializable
data class WatchPartySessionResponse(
    val party: WatchPartySummary,
    val ticket: String,
    val expiresAt: String,
    val socketPath: String,
    val invite: WatchPartyInvite? = null,
)

@Serializable
data class WatchPartyListResponse(val parties: List<WatchPartySummary> = emptyList())

@Serializable
private data class WatchPartyInviteResponse(val invite: WatchPartyInvite)

@Serializable
data class CatalogItem(
    val id: String,
    val type: String,
    val name: String,
    val poster: String? = null,
    val background: String? = null,
    val description: String? = null,
    val releaseInfo: String? = null,
    @Serializable(with = AnyTextSerializer::class) val logo: String? = null,
    @Serializable(with = AnyTextSerializer::class) val imdbRating: String? = null,
)

/** Some add-ons send a number, or something else, where the others send text. That must not cost the whole row. */
internal object AnyTextSerializer : JsonTransformingSerializer<String>(String.serializer()) {
    override fun transformDeserialize(element: JsonElement): JsonElement =
        JsonPrimitive((element as? JsonPrimitive)?.contentOrNull.orEmpty())
}

@Serializable
data class VideoItem(
    val id: String,
    val title: String? = null,
    val name: String? = null,
    val season: Int? = null,
    val episode: Int? = null,
    val released: String? = null,
    val available: Boolean? = null,
    val thumbnail: String? = null,
    val overview: String? = null,
    val description: String? = null,
)

@Serializable
data class TrailerItem(val source: String? = null, val type: String? = null)

@Serializable
data class TrailerStreamItem(val title: String? = null, val youtubeId: String? = null)

@Serializable
data class MetaItem(
    val id: String,
    val type: String,
    val name: String,
    val poster: String? = null,
    val background: String? = null,
    val logo: String? = null,
    val defaultVideoId: String? = null,
    val description: String? = null,
    val releaseInfo: String? = null,
    val runtime: String? = null,
    val genres: List<String> = emptyList(),
    val imdbRating: String? = null,
    val contentRating: String? = null,
    val director: List<String> = emptyList(),
    val cast: List<String> = emptyList(),
    val writer: List<String> = emptyList(),
    val country: String? = null,
    val awards: String? = null,
    val released: String? = null,
    val trailers: List<TrailerItem> = emptyList(),
    val trailerStreams: List<TrailerStreamItem> = emptyList(),
    val videos: List<VideoItem> = emptyList(),
    @kotlinx.serialization.SerialName("imdb_id") val imdbId: String? = null,
    val externalIds: JsonObject = JsonObject(emptyMap()),
)

fun MetaItem.progressAliases(): List<String> = buildList {
    add(id)
    imdbId?.let(::add)
    externalIds.forEach { (provider, value) ->
        value.jsonPrimitive.contentOrNull?.let { id ->
            add(if (id.contains(':')) id else "$provider:$id")
            if (provider.equals("imdb", ignoreCase = true)) add(id)
        }
    }
}.distinct()

@Serializable
data class StreamProxyHeaders(val request: Map<String, JsonElement> = emptyMap())
@Serializable
data class StreamBehaviorHints(
    val proxyHeaders: StreamProxyHeaders? = null,
    val filename: String? = null,
    val bingeGroup: String? = null,
)

@Serializable
data class PlaybackSource(
    val addonId: String,
    val sourceKey: String,
    val kind: String,
    val infoHash: String? = null,
    val fileIdx: String? = null,
    val name: String? = null,
    val title: String? = null,
    val filename: String? = null,
    val bingeGroup: String? = null,
)

@Serializable
data class StreamItem(
    val url: String? = null,
    val externalUrl: String? = null,
    val infoHash: String? = null,
    val sources: List<String> = emptyList(),
    val fileIdx: JsonElement? = null,
    val name: String? = null,
    val title: String? = null,
    val description: String? = null,
    val behaviorHints: StreamBehaviorHints? = null,
    /** Kept as sent, so one odd entry never costs the whole stream list. */
    val subtitles: JsonElement? = null,
)

internal fun StreamItem.requestHeaders(): Map<String, String> = behaviorHints?.proxyHeaders?.request.orEmpty()
    .mapNotNull { (key, value) -> value.jsonPrimitive.contentOrNull?.let { key to it } }
    .toMap()

internal fun StreamItem.sourceSubtitles(): List<SubtitleItem> = (subtitles as? JsonArray).orEmpty()
    .mapNotNull { runCatching { addonJson.decodeFromJsonElement<SubtitleItem>(it) }.getOrNull() }

@Serializable
data class StreamSource(val addonId: String, val addonName: String, val stream: StreamItem)

fun playbackSourceForStream(addonId: String, stream: StreamItem): PlaybackSource =
    addonJson.decodeFromJsonElement(coreValue(buildJsonObject {
        put("type", "playbackSource")
        put("addonId", addonId)
        put("stream", addonJson.encodeToJsonElement(stream))
    }))

fun isPlayableStream(stream: StreamItem): Boolean = coreValue(buildJsonObject {
    put("type", "isPlayableStream")
    put("p2pAvailable", media.conduit.mobile.p2pAllowed)
    put("stream", addonJson.encodeToJsonElement(stream))
}).jsonPrimitive.boolean

fun selectSavedStream(
    streams: List<StreamSource>,
    source: PlaybackSource?,
): StreamSource? = coreValue(buildJsonObject {
    put("type", "selectSavedStream")
    put("p2pAvailable", media.conduit.mobile.p2pAllowed)
    put("streams", addonJson.encodeToJsonElement(streams))
    put("source", addonJson.encodeToJsonElement(source))
}).let { value -> if (value is JsonNull) null else streams.getOrNull(value.jsonPrimitive.int) }

fun selectSingleAutoStream(
    streams: List<StreamSource>,
    excludedStream: StreamSource? = null,
): StreamSource? = coreValue(buildJsonObject {
    put("type", "selectSingleStream")
    put("p2pAvailable", media.conduit.mobile.p2pAllowed)
    put("streams", addonJson.encodeToJsonElement(streams))
    put("excluded", addonJson.encodeToJsonElement(excludedStream?.stream))
}).let { value -> if (value is JsonNull) null else streams.getOrNull(value.jsonPrimitive.int) }

/** Ranks supported streams for an automatic transition without changing provider order on ties. */
fun rankAutomaticStreams(
    streams: List<StreamSource>,
    previousSource: PlaybackSource? = null,
    savedSource: PlaybackSource? = null,
): List<StreamSource> = coreValue(buildJsonObject {
    put("type", "rankStreams")
    put("p2pAvailable", media.conduit.mobile.p2pAllowed)
    put("streams", addonJson.encodeToJsonElement(streams))
    put("previous", addonJson.encodeToJsonElement(previousSource))
    put("saved", addonJson.encodeToJsonElement(savedSource))
}).jsonArray.mapNotNull { index -> streams.getOrNull(index.jsonPrimitive.intOrNull ?: return@mapNotNull null) }

@Serializable
data class SubtitleItem(val id: String? = null, val url: String, val lang: String? = null, val addonName: String? = null)

@Serializable
private data class SubtitlesResponse(val subtitles: List<SubtitleItem> = emptyList())

@Serializable
private data class MetaResponse(val meta: MetaItem? = null)

@Serializable
private data class StreamsResponse(val streams: List<StreamItem> = emptyList())

@Serializable
private data class CatalogResponse(val metas: List<CatalogItem> = emptyList())

private val addonJson = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
}

private val metadataStringListFields = setOf("genres", "director", "cast", "writer")
private val metadataArrayFields = metadataStringListFields + setOf("trailers", "trailerStreams", "videos")
private val metadataTextFields = setOf(
    "description",
    "releaseInfo",
    "runtime",
    "imdbRating",
    "contentRating",
    "country",
    "awards",
    "released",
    "poster",
    "background",
    "logo",
)

/** Parses off the caller's thread. A long series' metadata would otherwise hold up the UI thread. */
private suspend inline fun <reified T> HttpResponse.decodeAddonBody(
    crossinline normalize: (JsonElement) -> JsonElement = { it },
): T {
    val text = bodyAsText()
    return withContext(Dispatchers.Default) {
        addonJson.decodeFromJsonElement(normalize(addonJson.parseToJsonElement(text)))
    }
}

private fun normalizeMetaResponse(value: JsonElement): JsonElement {
    val root = value as? JsonObject ?: return value
    val meta = root["meta"] as? JsonObject ?: return value
    val normalizedMeta = buildJsonObject {
        meta.forEach { (key, field) ->
            when {
                key in metadataStringListFields -> put(key, normalizeStringList(field))
                key in metadataArrayFields -> put(key, field as? JsonArray ?: JsonArray(emptyList()))
                key in metadataTextFields -> put(key, normalizeTextField(field))
                else -> put(key, field)
            }
        }
    }
    return buildJsonObject {
        root.forEach { (key, field) -> put(key, if (key == "meta") normalizedMeta else field) }
    }
}

private fun normalizeStringList(value: JsonElement): JsonArray = when (value) {
    is JsonArray -> JsonArray(
        value.mapNotNull { item ->
            (item as? JsonPrimitive)
                ?.takeIf(JsonPrimitive::isString)
                ?.contentOrNull
                ?.trim()
                ?.takeIf(String::isNotBlank)
        }.distinct().map(::JsonPrimitive),
    )
    is JsonPrimitive -> value.contentOrNull
        ?.trim()
        ?.takeIf(String::isNotBlank)
        ?.let(::JsonPrimitive)
        ?.let(::listOf)
        ?.let(::JsonArray)
        ?: JsonArray(emptyList())
    else -> JsonArray(emptyList())
}

private fun normalizeTextField(value: JsonElement): JsonElement =
    (value as? JsonPrimitive)
        ?.contentOrNull
        ?.trim()
        ?.takeIf(String::isNotBlank)
        ?.let(::JsonPrimitive)
        ?: JsonNull

@Serializable
data class HomeCatalog(
    val key: String,
    val title: String,
    val items: List<CatalogItem>,
    val addonId: String,
    val type: String,
    val catalogId: String,
    /** Add-on that returned this row, shown as attribution on search results. */
    val source: String? = null,
)

data class HomeCatalogResult(
    val catalogs: List<HomeCatalog>,
    val failedRequests: Int,
)

data class DiscoverCatalog(
    val addonId: String,
    val manifestUrl: String,
    val addonName: String,
    val type: String,
    val id: String,
    val name: String,
    val supportsGenre: Boolean,
    val genres: List<String>,
    val genreRequired: Boolean,
    /** What a collection is made of, or null for an add-on's own catalog. */
    val sources: List<JsonObject>? = null,
)

fun discoverCatalogs(addons: List<InstalledAddonSummary>): List<DiscoverCatalog> = addons
    .filter(InstalledAddonSummary::enabled)
    .flatMap { addon ->
        val addonName = addon.manifest["name"]?.jsonPrimitive?.contentOrNull ?: addon.manifestId
        addon.manifest["catalogs"]?.jsonArray.orEmpty().mapNotNull { it as? JsonObject }.mapNotNull { catalog ->
            val extras = catalog["extra"]?.jsonArray.orEmpty().mapNotNull { it as? JsonObject }
            if (extras.any { extra ->
                    extra["isRequired"]?.jsonPrimitive?.booleanOrNull == true &&
                        extra["name"]?.jsonPrimitive?.contentOrNull != "genre"
                }
            ) return@mapNotNull null
            val id = catalog["id"]?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
            val type = catalog["type"]?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
            val genre = extras.firstOrNull { it["name"]?.jsonPrimitive?.contentOrNull == "genre" }
            DiscoverCatalog(
                addonId = addon.id,
                manifestUrl = addon.manifestUrl,
                addonName = addonName,
                type = type,
                id = id,
                name = catalog["name"]?.jsonPrimitive?.contentOrNull ?: id.replaceFirstChar(Char::uppercase),
                supportsGenre = genre != null,
                genres = genre?.get("options")?.jsonArray.orEmpty().mapNotNull { it.jsonPrimitive.contentOrNull },
                genreRequired = genre?.get("isRequired")?.jsonPrimitive?.booleanOrNull == true,
                sources = addon.collectionSources(catalog),
            )
        }
    }

private data class SearchCatalogRequest(val addon: InstalledAddonSummary, val type: String, val id: String, val name: String)

internal fun InstalledAddonSummary.supportsResource(resource: String, type: String, id: String): Boolean {
    return coreValue(buildJsonObject {
        put("type", "supportsResource")
        put("manifest", manifest)
        put("resource", resource)
        put("mediaType", type)
        put("id", id)
    }).jsonPrimitive.boolean
}

@Serializable
data class RecoveryCodesResponse(val codes: List<String>)

@Serializable
data class MobileAuthStart(
    val requestId: String,
    val expiresAt: String,
    val authorizationUrl: String,
)

@Serializable
data class MobileAuthExchange(val token: String, val expiresAt: String)

/** A TV sign-in request: [verificationUrl] is shown as a QR code and [userCode] is confirmed on the phone. */
@Serializable
data class TvAuthStart(
    val requestId: String,
    val userCode: String,
    val expiresAt: String,
    val verificationUrl: String,
)

@Serializable
private data class TvAuthExchange(val status: String, val token: String? = null, val expiresAt: String? = null)

data class ValidatedServer(
    val authentication: AuthenticationConfiguration,
)

data class AuthenticatedSession(val token: String)

class ServerRequestException(message: String, val statusCode: Int? = null, val retryAfterMs: Long? = null) : Exception(message)

private const val CINEMETA_ORIGIN = "https://v3-cinemeta.strem.io/"
private const val CINEMETA_LIVE_ORIGIN = "https://cinemeta-live.strem.io/"

private fun String.isCutShort(): Boolean = trimEnd().let { it.endsWith("...") || it.endsWith("…") }

private data class MetadataCacheKey(val type: String, val id: String, val addons: List<InstalledAddonSummary>)

/** A title's details, and the [url] they came from. */
private data class CachedMeta(val url: String, val item: MetaItem)

private data class LiveDetails(val description: String?, val imdbRating: String?)

class ConduitApi(private val client: HttpClient = createPlatformHttpClient()) {
    private val metadataCache = linkedMapOf<MetadataCacheKey, CachedMeta>()

    /** What Cinemeta's live host answered, by its URL. Kept so that a title it cannot complete is not asked for again. */
    private val liveDetails = linkedMapOf<String, LiveDetails>()

    /** Who is signed in, for the lists of a collection that the server loads. */
    @Volatile
    internal var session: StoredSession? = null

    /** A title's details, when they were loaded before. */
    fun cachedMeta(addons: List<InstalledAddonSummary>, type: String, id: String): MetaItem? =
        metadataCache[MetadataCacheKey(type, id, addons.filter { it.enabled })]?.item

    suspend fun validate(baseUrl: String): ValidatedServer = try {
        validateServer(baseUrl)
    } catch (cause: ServerRequestException) {
        throw cause
    } catch (cause: Throwable) {
        if (cause is CancellationException) throw cause
        throw ServerRequestException(
            "Could not connect to this conduit server. Check that it is running and that the address is correct.",
        )
    }

    private suspend fun validateServer(baseUrl: String): ValidatedServer {
        val healthResponse = client.get("$baseUrl/health") {
            timeout {
                requestTimeoutMillis = 75_000
                socketTimeoutMillis = 75_000
            }
        }
        if (!healthResponse.status.isSuccess()) {
            throw ServerRequestException(
                "Health check returned HTTP ${healthResponse.status.value}",
                healthResponse.status.value,
            )
        }
        if (healthResponse.body<ServerHealth>().status != "ok") {
            throw ServerRequestException("The server returned an unexpected health response")
        }

        val configResponse = client.get("$baseUrl/v1/auth/config") {
            timeout {
                requestTimeoutMillis = 75_000
                socketTimeoutMillis = 75_000
            }
        }
        if (!configResponse.status.isSuccess()) {
            throw ServerRequestException(
                "Authentication discovery returned HTTP ${configResponse.status.value}",
                configResponse.status.value,
            )
        }
        return ValidatedServer(configResponse.body())
    }

    suspend fun sessionExpiry(baseUrl: String, token: String): String? {
        val response = client.get("$baseUrl/api/auth/get-session") { bearerAuth(token) }
        if (!response.status.isSuccess()) return null
        return response.body<JsonObject>()["session"]?.jsonObject
            ?.get("expiresAt")?.jsonPrimitive?.contentOrNull
    }

    suspend fun bootstrap(baseUrl: String, token: String): BootstrapResponse {
        val response = client.get("$baseUrl/v1/bootstrap") { bearerAuth(token) }
        if (!response.status.isSuccess()) {
            throw ServerRequestException(
                if (response.status.value == 401) "Your session has expired" else
                    "Synchronization returned HTTP ${response.status.value}",
                response.status.value,
            )
        }
        return response.body()
    }

    suspend fun applyProgressOperation(
        baseUrl: String,
        token: String,
        profileId: String,
        operationId: String,
        operation: ProgressOperation,
    ): ProgressOperationResult {
        val response = client.post("$baseUrl/v1/profiles/$profileId/progress/operations") {
            bearerAuth(token)
            contentType(ContentType.Application.Json)
            setBody(ProgressOperationRequest(operationId, operation))
        }
        if (!response.status.isSuccess()) {
            throw ServerRequestException("Progress operation returned HTTP ${response.status.value}", response.status.value, response.headers["Retry-After"]?.toLongOrNull()?.coerceIn(0, 86400)?.times(1000))
        }
        return response.body()
    }

    suspend fun progressSnapshotPage(
        baseUrl: String,
        token: String,
        profileId: String,
        boundary: Long? = null,
        generation: Long? = null,
        afterVideoId: String? = null,
        limit: Int = 200,
    ): ProgressSnapshotPage {
        val parameters = buildList {
            add("limit=$limit")
            boundary?.let { add("boundary=$it") }
            generation?.let { add("generation=$it") }
            afterVideoId?.let { add("afterVideoId=${it.encodeURLPathPart()}") }
        }.joinToString("&")
        val response = client.get("$baseUrl/v1/profiles/$profileId/progress/snapshot?$parameters") { bearerAuth(token) }
        if (!response.status.isSuccess()) throw ServerRequestException(response.bodyAsText().ifBlank { "Progress snapshot returned HTTP ${response.status.value}" }, response.status.value)
        return response.body()
    }

    suspend fun progressChanges(
        baseUrl: String,
        token: String,
        profileId: String,
        generation: Long,
        after: Long,
        limit: Int = 200,
    ): ProgressChangesPage {
        val response = client.get("$baseUrl/v1/profiles/$profileId/progress/changes?generation=$generation&after=$after&limit=$limit") { bearerAuth(token) }
        if (!response.status.isSuccess()) throw ServerRequestException(response.bodyAsText().ifBlank { "Progress changes returned HTTP ${response.status.value}" }, response.status.value)
        return response.body()
    }

    suspend fun signIn(baseUrl: String, email: String, password: String): AuthenticatedSession {
        return authenticate(
            "$baseUrl/api/auth/sign-in/email",
            buildJsonObject { put("email", email.trim()); put("password", password) },
        )
    }

    suspend fun register(baseUrl: String, email: String, password: String): AuthenticatedSession {
        return authenticate(
            "$baseUrl/api/auth/sign-up/email",
            buildJsonObject {
                put("email", email.trim())
                put("password", password)
                put("name", "conduit account")
            },
        )
    }

    suspend fun recoverAccount(baseUrl: String, email: String, code: String, password: String) {
        val response = client.post("$baseUrl/v1/auth/recover") {
            contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("email", email.trim()); put("code", code.trim()); put("password", password) })
        }
        if (!response.status.isSuccess()) throw ServerRequestException(response.bodyAsText().ifBlank { "Recovery failed" }, response.status.value)
    }

    private suspend fun authenticate(url: String, credentials: JsonElement): AuthenticatedSession {
        val response = client.post(url) {
            contentType(ContentType.Application.Json)
            setBody(credentials)
        }
        if (!response.status.isSuccess()) {
            val serverMessage = runCatching {
                Json.parseToJsonElement(response.bodyAsText())
                    .jsonObject["message"]?.jsonPrimitive?.contentOrNull
            }.getOrNull()
            throw ServerRequestException(
                if (response.status.value == 401) "Incorrect email or password" else
                    serverMessage ?: "Authentication returned HTTP ${response.status.value}",
                response.status.value,
            )
        }
        val token = response.headers["set-auth-token"]
            ?: throw ServerRequestException("The server did not return a mobile session")
        return AuthenticatedSession(token)
    }

    suspend fun signOut(baseUrl: String, token: String) {
        client.post("$baseUrl/api/auth/sign-out") { bearerAuth(token) }
    }

    suspend fun createHousehold(
        baseUrl: String,
        token: String,
        householdName: String,
        profileName: String,
    ) {
        val response = client.post("$baseUrl/v1/households") {
            bearerAuth(token)
            contentType(ContentType.Application.Json)
            setBody(
                buildJsonObject {
                    put("name", householdName.trim())
                    put("profileName", profileName.trim())
                },
            )
        }
        if (!response.status.isSuccess()) {
            throw ServerRequestException(
                "Household creation returned HTTP ${response.status.value}",
                response.status.value,
            )
        }
    }

    suspend fun createProfile(
        baseUrl: String, token: String, householdId: String, name: String,
        isKids: Boolean, addons: JsonObject, avatarColor: String?, avatarUrl: String?, parentalPin: String? = null,
        ratingLimit: JsonObject = JsonObject(emptyMap()),
    ): ProfileSummary {
        val response = client.post("$baseUrl/v1/households/$householdId/profiles") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(buildJsonObject {
                put("name", name.trim()); put("isKids", isKids); avatarColor?.let { put("avatarColor", it) }
                avatarUrl?.let { put("avatarUrl", it) }
                (addons + ratingLimit).forEach { (key, value) -> put(key, value) }
                parentalPin?.let { put("currentPin", it) }
            })
        }
        if (!response.status.isSuccess()) throw serverMessage(response, "Profile creation")
        return response.body<ProfileResponse>().profile
    }

    suspend fun updateProfile(
        baseUrl: String, token: String, profileId: String, name: String,
        isKids: Boolean, avatarColor: String?, avatarUrl: String?, parentalPin: String? = null,
        ratingLimit: JsonObject = JsonObject(emptyMap()),
    ): ProfileSummary {
        val response = client.patch("$baseUrl/v1/profiles/$profileId") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(buildJsonObject {
                put("name", name.trim()); put("isKids", isKids); if (avatarColor == null) put("avatarColor", kotlinx.serialization.json.JsonNull) else put("avatarColor", avatarColor)
                if (avatarUrl == null) put("avatarUrl", kotlinx.serialization.json.JsonNull) else put("avatarUrl", avatarUrl)
                ratingLimit.forEach { (key, value) -> put(key, value) }
                parentalPin?.let { put("currentPin", it) }
            })
        }
        if (!response.status.isSuccess()) throw serverMessage(response, "Profile update")
        return response.body<ProfileResponse>().profile
    }

    /** Returns when the server accepted [proof]. */
    suspend fun unlockProfile(baseUrl: String, token: String, profileId: String, proof: PinProof) {
        val response = client.post("$baseUrl/v1/profiles/$profileId/unlock") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(buildJsonObject { putProof(proof) })
        }
        // Only the server's own answer opens a profile, not a Wi-Fi sign-in page that says 200.
        if (response.status != HttpStatusCode.NoContent) throw serverMessage(response, "Unlocking")
    }

    /** Sets the PIN at [path], or removes it with a null [pin]. Returns the household's profiles. */
    suspend fun savePin(baseUrl: String, token: String, path: String, pin: String?, proof: PinProof): List<ProfileSummary> {
        val response = client.put("$baseUrl$path") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("pin", pin); putProof(proof) })
        }
        if (!response.status.isSuccess()) throw serverMessage(response, "PIN change")
        return response.body<PinResponse>().household.profiles
    }

    private fun JsonObjectBuilder.putProof(proof: PinProof) {
        when (proof) {
            PinProof.None -> Unit
            is PinProof.Pin -> put("currentPin", proof.pin)
            is PinProof.Password -> put("accountPassword", proof.password)
        }
    }

    suspend fun addonCount(baseUrl: String, token: String, profileId: String): Int {
        val response = client.get("$baseUrl/v1/profiles/$profileId/addons") { bearerAuth(token) }
        if (!response.status.isSuccess()) throw serverMessage(response, "Add-on list")
        return response.body<AddonsResponse>().addons.size
    }

    /** Links, copies, or with a null [choice] stops linking. */
    suspend fun applyAddonChoice(baseUrl: String, token: String, profileId: String, choice: AddonChoice?, profiles: List<ProfileSummary>) {
        val copy = choice != null && choice.action != AddonAction.Link
        val url = "$baseUrl/v1/profiles/$profileId"
        val response = client.request(if (copy) "$url/addons/copy" else url) {
            method = if (copy) HttpMethod.Post else HttpMethod.Patch
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(
                if (copy) buildJsonObject {
                    put("sourceProfileId", choice.sourceId)
                    put("mode", if (choice.action == AddonAction.Replace) "replace" else "merge")
                } else addonLinkFields(choice?.sourceId, profiles),
            )
        }
        if (!response.status.isSuccess()) throw serverMessage(response, "Add-on change")
    }

    suspend fun updateHomeRows(baseUrl: String, token: String, profileId: String, homeRows: List<HomeRowSetting>): ProfileSummary {
        val response = client.patch("$baseUrl/v1/profiles/$profileId") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(buildJsonObject {
                put("homeRows", JsonArray(homeRows.map { row ->
                    buildJsonObject {
                        put("key", row.key); put("enabled", row.enabled); row.title?.let { put("title", it) }
                    }
                }))
            })
        }
        if (!response.status.isSuccess()) throw ServerRequestException("Home rows update returned HTTP ${response.status.value}", response.status.value)
        return response.body<ProfileResponse>().profile
    }

    /** Adds a collection, or replaces the one with its id. */
    /** Age ratings of up to 100 titles. One that could not be checked is left out. */
    suspend fun certifications(baseUrl: String, token: String, titles: List<RatedTitle>): List<Certification> {
        val response = client.post("$baseUrl/v1/metadata/certifications") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(CertificationsRequest(titles))
        }
        if (!response.status.isSuccess()) throw serverMessage(response, "Age rating check")
        return response.body<CertificationsResponse>().certifications
    }

    suspend fun saveCollection(baseUrl: String, token: String, profileId: String, collection: MediaCollection): ProfileSummary {
        val response = client.put("$baseUrl/v1/profiles/$profileId/collections/${collection.id.encodeURLPathPart()}") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("name", collection.name); put("sources", JsonArray(collection.sources)) })
        }
        if (!response.status.isSuccess()) throw serverMessage(response, "Collection change")
        return response.body<ProfileResponse>().profile
    }

    /** Finds franchises, people, or networks on TMDB by name. [type] is a key of [TmdbLists]. */
    internal suspend fun findTmdbLists(type: String, query: String): List<TmdbList> {
        val session = session ?: return emptyList()
        val response = client.get("${session.serverBaseUrl}/v1/metadata/lists") {
            bearerAuth(session.token); parameter("type", type); parameter("query", query)
        }
        if (!response.status.isSuccess()) throw serverMessage(response, "TMDB search")
        return response.body<TmdbListsResponse>().lists
    }

    /** The titles of a list on TMDB after the first [skip]. On Home these take turns but keep the server's usual timeout. */
    internal suspend fun loadTmdbTitles(type: String, id: String, skip: Int, home: HomeRequests? = null): List<CatalogItem> {
        val session = session ?: return emptyList()
        val url = "${session.serverBaseUrl}/v1/metadata/lists/${type.encodeURLPathPart()}/${id.encodeURLPathPart()}"
        val response = home.turn(url) { client.get(url) { bearerAuth(session.token); parameter("skip", skip) } }
        if (!response.status.isSuccess()) throw ServerRequestException("TMDB list returned HTTP ${response.status.value}", response.status.value)
        return response.decodeAddonBody<CatalogResponse>().metas
    }

    suspend fun deleteCollection(baseUrl: String, token: String, profileId: String, id: String) {
        val response = client.delete("$baseUrl/v1/profiles/$profileId/collections/${id.encodeURLPathPart()}") { bearerAuth(token) }
        if (!response.status.isSuccess()) throw serverMessage(response, "Collection change")
    }

    suspend fun profileTransferWebUrl(baseUrl: String): String? {
        val response = client.get("$baseUrl/v1/auth/config")
        if (!response.status.isSuccess()) throw profileTransferError(response)
        return response.body<AuthenticationConfiguration>().webUrl
    }

    suspend fun exportProfile(baseUrl: String, token: String, profileId: String, includeSecrets: Boolean = false): JsonObject {
        val response = client.get("$baseUrl/v1/profiles/${profileId.encodeURLPathPart()}/export") {
            bearerAuth(token)
            url { parameters.append("includeSecrets", includeSecrets.toString()) }
        }
        if (!response.status.isSuccess()) throw profileTransferError(response)
        return response.body()
    }

    suspend fun previewProfileImport(baseUrl: String, token: String, profileId: String, data: JsonObject): ProfileImportPreview {
        val response = client.post("$baseUrl/v1/profiles/${profileId.encodeURLPathPart()}/import/preview") {
            bearerAuth(token)
            contentType(ContentType.Application.Json)
            setBody(data)
        }
        if (!response.status.isSuccess()) throw profileTransferError(response)
        return response.body()
    }

    suspend fun importProfile(baseUrl: String, token: String, profileId: String, data: JsonObject, mode: ProfileImportMode) {
        val response = client.post("$baseUrl/v1/profiles/${profileId.encodeURLPathPart()}/import") {
            bearerAuth(token)
            contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("mode", mode.value); put("data", data) })
        }
        if (!response.status.isSuccess()) throw profileTransferError(response)
    }

    private suspend fun profileTransferError(response: HttpResponse) = serverMessage(response, "Profile transfer")

    private suspend fun serverMessage(response: HttpResponse, action: String): ServerRequestException {
        val body = response.bodyAsText()
        val message = runCatching {
            Json.parseToJsonElement(body).jsonObject["message"]?.jsonPrimitive?.contentOrNull
        }.getOrNull()
        return ServerRequestException(message ?: "$action returned HTTP ${response.status.value}", response.status.value)
    }

    suspend fun installAddon(baseUrl: String, token: String, profileId: String, rawUrl: String) {
        val manifestUrl = rawUrl.trim().let { if (it.startsWith("stremio://")) "https://${it.removePrefix("stremio://")}" else it }
        val manifestResponse = client.get(manifestUrl)
        if (!manifestResponse.status.isSuccess()) throw ServerRequestException("Manifest returned HTTP ${manifestResponse.status.value}")
        val manifest = manifestResponse.body<JsonObject>()
        val response = client.post("$baseUrl/v1/profiles/$profileId/addons") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("manifestUrl", manifestUrl); put("manifest", manifest) })
        }
        if (!response.status.isSuccess()) throw ServerRequestException(response.bodyAsText().ifBlank { "Add-on installation returned HTTP ${response.status.value}" }, response.status.value)
    }

    suspend fun setAddonEnabled(baseUrl: String, token: String, profileId: String, addonId: String, enabled: Boolean) {
        val response = client.patch("$baseUrl/v1/profiles/$profileId/addons/$addonId") {
            bearerAuth(token); contentType(ContentType.Application.Json); setBody(buildJsonObject { put("enabled", enabled) })
        }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to update add-on", response.status.value)
    }

    suspend fun moveAddon(baseUrl: String, token: String, profileId: String, addonId: String, position: Int) {
        val response = client.patch("$baseUrl/v1/profiles/$profileId/addons/$addonId") {
            bearerAuth(token); contentType(ContentType.Application.Json); setBody(buildJsonObject { put("position", position) })
        }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to reorder add-on", response.status.value)
    }

    suspend fun removeAddon(baseUrl: String, token: String, profileId: String, addonId: String) {
        val response = client.delete("$baseUrl/v1/profiles/$profileId/addons/$addonId") { bearerAuth(token) }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to remove add-on", response.status.value)
    }

    suspend fun synchronizeProfile(
        baseUrl: String,
        token: String,
        profileId: String,
        progressOverride: List<ProgressSummary>? = null,
    ): ProfileSnapshot =
        coroutineScope {
            suspend fun get(path: String) = client.get("$baseUrl$path") { bearerAuth(token) }
            val addons = async { get("/v1/profiles/$profileId/addons") }
            val library = async { get("/v1/profiles/$profileId/library") }
            val progress = if (progressOverride == null) {
                async { get("/v1/profiles/$profileId/progress?view=status&limit=1000") }
            } else {
                null
            }
            val history = if (progressOverride == null) {
                async { get("/v1/profiles/$profileId/progress?view=history&limit=1000") }
            } else {
                null
            }
            val continueWatching = if (progressOverride == null) {
                async {
                    val items = mutableListOf<ProgressSummary>()
                    var offset = 0
                    do {
                        val response = get("/v1/profiles/$profileId/progress?view=continue&limit=1000&offset=$offset")
                        if (!response.status.isSuccess()) {
                            throw ServerRequestException("Profile synchronization returned HTTP ${response.status.value}", response.status.value)
                        }
                        val page = response.body<ProgressResponse>()
                        items.addAll(page.items)
                        offset = page.nextOffset ?: break
                    } while (true)
                    items.toList()
                }
            } else {
                null
            }
            val queue = async { get("/v1/profiles/$profileId/queue") }
            val queueResponse = queue.await()
            val progressResponses = listOfNotNull(progress?.await(), history?.await())
            val responses = listOf(addons.await(), library.await()) + progressResponses
            responses.firstOrNull { !it.status.isSuccess() }?.let { response ->
                throw ServerRequestException(
                    if (response.status.value == 401) "Your session has expired" else
                        "Profile synchronization returned HTTP ${response.status.value}",
                    response.status.value,
                )
            }
            ProfileSnapshot(
                profileId = profileId,
                addons = responses[0].body<AddonsResponse>().addons,
                library = responses[1].body<LibraryResponse>().items,
                progress = progressOverride ?: responses[2].body<ProgressResponse>().items,
                history = progressOverride ?: responses[3].body<ProgressResponse>().items,
                continueWatching = latestProgressByTitle(
                    (progressOverride ?: continueWatching?.await().orEmpty())
                        .filter { it.continueWatching && !it.dismissed },
                ),
                queue = if (queueResponse.status.value == 404) emptyList() else {
                    if (!queueResponse.status.isSuccess()) {
                        throw ServerRequestException("Profile synchronization returned HTTP ${queueResponse.status.value}", queueResponse.status.value)
                    }
                    queueResponse.body<PlaybackQueueResponse>().items
                },
            )
        }

    suspend fun replaceQueue(
        baseUrl: String,
        token: String,
        profileId: String,
        items: List<PlaybackQueueItem>,
    ) {
        val response = client.put("$baseUrl/v1/profiles/$profileId/queue") {
            bearerAuth(token)
            contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("items", Json.encodeToJsonElement(items)) })
        }
        if (!response.status.isSuccess()) {
            throw ServerRequestException("Unable to update queue", response.status.value)
        }
    }

    suspend fun saveLibraryItem(
        baseUrl: String,
        token: String,
        profileId: String,
        item: CatalogItem,
        runtime: String? = null,
    ): LibraryItemSummary {
        val response = client.put(
            "$baseUrl/v1/profiles/$profileId/library/${item.type.encodeURLPathPart()}/${item.id.encodeURLPathPart()}",
        ) {
            bearerAuth(token)
            contentType(ContentType.Application.Json)
            setBody(buildJsonObject {
                put("name", item.name)
                item.poster?.let { put("poster", it) }
                item.background?.let { put("background", it) }
                item.description?.let { put("description", it) }
                item.releaseInfo?.let { put("releaseInfo", it) }
                runtime?.let { put("runtime", it) }
            })
        }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to save library item", response.status.value)
        return response.body<LibraryItemResponse>().item
    }

    suspend fun removeLibraryItem(
        baseUrl: String,
        token: String,
        profileId: String,
        mediaType: String,
        mediaId: String,
    ) {
        val response = client.delete(
            "$baseUrl/v1/profiles/$profileId/library/${mediaType.encodeURLPathPart()}/${mediaId.encodeURLPathPart()}",
        ) { bearerAuth(token) }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to remove library item", response.status.value)
    }

    suspend fun setProgressWatched(
        baseUrl: String,
        token: String,
        profileId: String,
        progress: ProgressSummary?,
        item: CatalogItem,
        video: VideoItem?,
        watched: Boolean,
    ): ProgressSummary {
        val videoId = progress?.videoId ?: video?.id ?: item.id
        val url = "$baseUrl/v1/profiles/$profileId/progress/${videoId.encodeURLPathPart()}"
        val response = if (progress != null) {
            client.patch(url) {
                bearerAuth(token)
                contentType(ContentType.Application.Json)
                setBody(buildJsonObject { put("watched", watched) })
            }
        } else {
            client.put(url) {
                bearerAuth(token)
                contentType(ContentType.Application.Json)
                setBody(buildJsonObject {
                    put("mediaType", item.type)
                    put("mediaId", item.id)
                    put("name", item.name)
                    item.poster?.let { put("poster", it) }
                    video?.title?.let { put("videoTitle", it) }
                    video?.season?.let { put("season", it) }
                    video?.episode?.let { put("episode", it) }
                    put("positionMs", 0)
                    put("durationMs", 0)
                    put("watched", watched)
                })
            }
        }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to update watch state", response.status.value)
        return response.body<ProgressItemResponse>().item
            ?: throw ServerRequestException("The server did not return watch state")
    }

    suspend fun setProgressDismissed(
        baseUrl: String,
        token: String,
        profileId: String,
        videoId: String,
        dismissed: Boolean,
    ) {
        val response = client.patch("$baseUrl/v1/profiles/$profileId/progress/${videoId.encodeURLPathPart()}") {
            bearerAuth(token)
            contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("dismissed", dismissed) })
        }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to update Continue Watching", response.status.value)
    }

    suspend fun deleteProgress(baseUrl: String, token: String, profileId: String, videoId: String) {
        val response = client.delete("$baseUrl/v1/profiles/$profileId/progress/${videoId.encodeURLPathPart()}") {
            bearerAuth(token)
        }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to remove watch history", response.status.value)
    }

    suspend fun loadProgress(baseUrl: String, token: String, profileId: String, videoId: String): ProgressSummary? {
        val response = client.get("$baseUrl/v1/profiles/$profileId/progress/${videoId.encodeURLPathPart()}") { bearerAuth(token) }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to load playback progress", response.status.value)
        return response.body<ProgressItemResponse>().item
    }

    suspend fun saveProgress(
        baseUrl: String, token: String, profileId: String, videoId: String,
        mediaType: String, mediaId: String, name: String, poster: String?,
        videoTitle: String?, season: Int?, episode: Int?, positionMs: Long, durationMs: Long,
        playbackSource: PlaybackSource? = null,
        clearPlaybackSource: Boolean = false,
        watched: Boolean? = null,
        checkpointSessionId: String? = null,
        checkpointSequence: Long? = null,
        checkpointUpdatedAt: String? = null,
    ): ProgressSummary? {
        if (durationMs < 0) return null
        val response = client.put("$baseUrl/v1/profiles/$profileId/progress/${videoId.encodeURLPathPart()}") {
            bearerAuth(token); contentType(ContentType.Application.Json); setBody(buildJsonObject {
                put("mediaType", mediaType); put("mediaId", mediaId); put("name", name)
                poster?.let { put("poster", it) }; videoTitle?.let { put("videoTitle", it) }
                season?.let { put("season", it) }; episode?.let { put("episode", it) }
                when {
                    clearPlaybackSource -> put("playbackSource", JsonNull)
                    playbackSource != null -> put("playbackSource", addonJson.encodeToJsonElement(playbackSource))
                }
                watched?.let { put("watched", it) }
                checkpointSessionId?.let { put("checkpointSessionId", it) }
                checkpointSequence?.let { put("checkpointSequence", it) }
                checkpointUpdatedAt?.let { put("checkpointUpdatedAt", it) }
                put("positionMs", positionMs.coerceAtLeast(0)); put("durationMs", durationMs.coerceAtLeast(0))
            })
        }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to save playback progress", response.status.value)
        return response.body<ProgressItemResponse>().item
            ?: throw ServerRequestException("The server did not return playback progress")
    }

    suspend fun listWatchParties(baseUrl: String, token: String, profileId: String): List<WatchPartySummary> {
        val response = client.get("$baseUrl/v1/watch-parties?profileId=${profileId.encodeURLPathPart()}") { bearerAuth(token) }
        if (!response.status.isSuccess()) throw partyError(response, "Unable to load watch parties")
        return response.body<WatchPartyListResponse>().parties
    }

    suspend fun createWatchParty(baseUrl: String, token: String, profileId: String, mode: String, media: WatchPartyMedia? = null): WatchPartySessionResponse {
        val response = client.post("$baseUrl/v1/watch-parties") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(buildJsonObject {
                put("profileId", profileId); put("mode", mode)
                media?.let { put("media", buildJsonObject {
                    put("type", media.type); put("mediaId", media.mediaId); put("videoId", media.videoId); put("title", media.title)
                    media.poster?.let { put("poster", it) }; media.videoTitle?.let { put("videoTitle", it) }; media.season?.let { put("season", it) }; media.episode?.let { put("episode", it) }
                }) }
            })
        }
        if (!response.status.isSuccess()) throw partyError(response, "Unable to create watch party")
        return response.body()
    }

    suspend fun joinWatchParty(baseUrl: String, token: String, partyId: String, profileId: String): WatchPartySessionResponse {
        val response = client.post("$baseUrl/v1/watch-parties/$partyId/join") {
            bearerAuth(token); contentType(ContentType.Application.Json); setBody(buildJsonObject { put("profileId", profileId) })
        }
        if (!response.status.isSuccess()) throw partyError(response, "Unable to join watch party")
        return response.body()
    }

    suspend fun acceptWatchPartyInvite(baseUrl: String, token: String, invite: String, profileId: String): WatchPartySessionResponse {
        val response = client.post("$baseUrl/v1/watch-parties/invites/${invite.trim().substringAfterLast('/').substringBefore('?').encodeURLPathPart()}/accept") {
            bearerAuth(token); contentType(ContentType.Application.Json); setBody(buildJsonObject { put("profileId", profileId) })
        }
        if (!response.status.isSuccess()) throw partyError(response, "Unable to accept invitation")
        return response.body()
    }

    /** Opens a request a phone can fill with an invitation link; [WatchPartyHandoff.url] is shown as a QR code. */
    suspend fun startWatchPartyHandoff(baseUrl: String, token: String): WatchPartyHandoff {
        val response = client.post("$baseUrl/v1/watch-parties/handoff") { bearerAuth(token) }
        if (!response.status.isSuccess()) throw partyError(response, "Phone handoff is unavailable on this server")
        return response.body()
    }

    /** Returns the invitation token once a phone has sent one, or null while still waiting. */
    suspend fun collectWatchPartyHandoff(baseUrl: String, token: String, requestId: String): String? {
        val response = client.post("$baseUrl/v1/watch-parties/handoff/$requestId/collect") { bearerAuth(token) }
        if (!response.status.isSuccess()) throw partyError(response, "This request expired")
        return response.body<JsonObject>()["token"]?.jsonPrimitive?.contentOrNull
    }

    suspend fun createWatchPartyInvite(baseUrl: String, token: String, partyId: String, profileId: String): WatchPartyInvite {
        val response = client.post("$baseUrl/v1/watch-parties/$partyId/invites") { bearerAuth(token); contentType(ContentType.Application.Json); setBody(buildJsonObject { put("profileId", profileId) }) }
        if (!response.status.isSuccess()) throw partyError(response, "Unable to create invitation")
        return response.body<WatchPartyInviteResponse>().invite
    }

    suspend fun leaveWatchParty(baseUrl: String, token: String, partyId: String, profileId: String) {
        val response = client.post("$baseUrl/v1/watch-parties/$partyId/leave") {
            bearerAuth(token); contentType(ContentType.Application.Json); setBody(buildJsonObject { put("profileId", profileId) })
        }
        if (!response.status.isSuccess()) throw partyError(response, "Unable to leave watch party")
    }

    suspend fun endWatchParty(baseUrl: String, token: String, partyId: String, profileId: String) {
        val response = client.post("$baseUrl/v1/watch-parties/$partyId/end") { bearerAuth(token); contentType(ContentType.Application.Json); setBody(buildJsonObject { put("profileId", profileId) }) }
        if (!response.status.isSuccess()) throw partyError(response, "Unable to end watch party")
    }

    suspend fun refreshWatchPartyTicket(baseUrl: String, token: String, partyId: String, profileId: String): WatchPartyTicket {
        val response = client.post("$baseUrl/v1/watch-parties/$partyId/ticket") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("profileId", profileId) })
        }
        if (!response.status.isSuccess()) throw ServerRequestException("Party access is unavailable", response.status.value)
        return response.body()
    }

    suspend fun updateWatchPartyMedia(baseUrl: String, token: String, partyId: String, profileId: String, media: WatchPartyMedia?) {
        val response = client.patch("$baseUrl/v1/watch-parties/$partyId/media") {
            bearerAuth(token); contentType(ContentType.Application.Json)
            setBody(WatchPartyMediaUpdate(profileId, media))
        }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to update party media", response.status.value)
    }

    /**
     * Loads the profile's visible home rows and emits the rows so far, in saved order, each time one
     * answers, starting when there is a title to show. The last value is the complete result. Hidden rows
     * are not requested. A row that has not answered yet, or fails, keeps its copy from [previous]. Those are
     * emitted at once in their new order, so a reload neither blanks nor moves rows already on screen.
     */
    fun loadHomeCatalogs(
        addons: List<InstalledAddonSummary>,
        settings: List<HomeRowSetting> = emptyList(),
        previous: List<HomeCatalog> = emptyList(),
    ): Flow<HomeCatalogResult> = flow {
        val rows = arrangeHomeRows(addons, settings).filter { it.enabled }
        val earlier = previous.associateBy { it.key }
        val answers = mutableMapOf<String, Result<HomeCatalog>>()
        suspend fun emitRows() {
            val catalogs = rows.mapNotNull { row ->
                answers[row.key]?.getOrNull() ?: earlier[row.key]?.copy(title = row.title)
            }
            if (answers.size == rows.size || catalogs.any { it.items.isNotEmpty() }) {
                emit(HomeCatalogResult(catalogs, failedRequests = answers.values.count { it.isFailure }))
            }
        }
        emitRows()
        val requests = HomeRequests()
        rows.map { row -> flow { emit(row.key to runCatching { loadHomeCatalog(row, addons, requests) }) } }
            .merge()
            .collect { (key, answer) ->
                answers[key] = answer
                emitRows()
            }
    }.flowOn(Dispatchers.Default)

    private suspend fun loadHomeCatalog(row: HomeRow, addons: List<InstalledAddonSummary>, requests: HomeRequests): HomeCatalog {
        fun catalog(items: List<CatalogItem>) = HomeCatalog(row.key, row.title, items, row.addonId, row.type, row.catalogId)
        row.sources?.let { return catalog(loadCollection(addons, it, home = requests).items) }
        val manifestUrl = row.manifestUrl.substringBefore('?').substringBefore('#')
        val base = manifestUrl.substringBeforeLast('/', manifestUrl).trimEnd('/')
        val response = catalogResponse("$base/catalog/${row.type.encodeURLPathPart()}/${row.catalogId.encodeURLPathPart()}.json", requests)
        if (!response.status.isSuccess()) {
            throw ServerRequestException("${row.title} returned HTTP ${response.status.value}")
        }
        return catalog(response.decodeAddonBody<CatalogResponse>().metas)
    }

    suspend fun loadMeta(
        addons: List<InstalledAddonSummary>,
        type: String,
        id: String,
        refresh: Boolean = false,
    ): MetaItem {
        val key = MetadataCacheKey(type, id, addons.filter { it.enabled })
        if (!refresh) metadataCache[key]?.let { return it.item }
        val candidates = addons.filter { it.enabled && it.supportsResource("meta", type, id) }
        if (candidates.isEmpty()) throw ServerRequestException("No installed add-on provides metadata for this title")
        return supervisorScope {
            val results = Channel<Result<CachedMeta>>(candidates.size)
            val jobs = candidates.map { addon -> launch {
                results.send(runCatching {
                    val url = resourceUrl(addon.manifestUrl, "meta", type, id)
                    val response = client.get(url)
                    if (!response.status.isSuccess()) error("metadata request failed")
                    val metadata = response.decodeAddonBody<MetaResponse>(::normalizeMetaResponse).meta
                        ?: error("add-on returned no metadata")
                    CachedMeta(url, metadata)
                })
            } }
            var lastFailure: Throwable? = null
            repeat(candidates.size) {
                val result = results.receive()
                result.getOrNull()?.let { metadata ->
                    jobs.forEach { it.cancel() }
                    if (metadataCache.size >= 128) metadataCache.remove(metadataCache.keys.first())
                    metadataCache[key] = metadata
                    return@supervisorScope metadata.item
                }
                lastFailure = result.exceptionOrNull()
            }
            throw ServerRequestException(lastFailure?.message ?: "No installed add-on returned metadata for this title")
        }
    }

    /**
     * Fills in what Cinemeta left out of a title [loadMeta] loaded: a description it cut mid-word, or a missing
     * rating. Its live host usually has both. This is a second request, so callers show the title first. Without
     * a quick answer the title stays as it was. Null when the title is not loaded.
     */
    suspend fun completeMeta(addons: List<InstalledAddonSummary>, type: String, id: String): MetaItem? {
        val key = MetadataCacheKey(type, id, addons.filter { it.enabled })
        val cached = metadataCache[key] ?: return null
        val metadata = cached.item
        val cut = metadata.description?.isCutShort() == true
        val unrated = metadata.imdbRating.isNullOrBlank()
        if (!cached.url.startsWith(CINEMETA_ORIGIN) || (!cut && !unrated)) return metadata
        val url = CINEMETA_LIVE_ORIGIN + cached.url.removePrefix(CINEMETA_ORIGIN)
        val live = liveDetails[url] ?: runCatching {
            val response = client.get(url) { timeout { requestTimeoutMillis = 1_500 } }
            if (!response.status.isSuccess()) error("live metadata request failed")
            response.decodeAddonBody<MetaResponse>(::normalizeMetaResponse).meta
                ?.let { LiveDetails(it.description, it.imdbRating) }
        }.getOrNull()
        currentCoroutineContext().ensureActive()
        if (live == null) return metadata
        if (liveDetails.size >= 128) liveDetails.remove(liveDetails.keys.first())
        liveDetails[url] = live
        val completed = metadata.copy(
            description = live.description?.takeIf { cut && it.isNotBlank() && !it.isCutShort() } ?: metadata.description,
            imdbRating = if (unrated) live.imdbRating?.takeIf(String::isNotBlank) else metadata.imdbRating,
        )
        // A refresh may have replaced the title meanwhile.
        if (metadataCache[key] === cached) metadataCache[key] = cached.copy(item = completed)
        return completed
    }

    suspend fun loadStreams(
        addons: List<InstalledAddonSummary>,
        type: String,
        videoId: String,
        debugLogging: Boolean = false,
    ): List<StreamSource> = coroutineScope {
        val results = addons.filter { it.enabled && it.supportsResource("stream", type, videoId) }.map { addon ->
            async {
                val started = TimeSource.Monotonic.markNow()
                val result = runCatching {
                    val response = client.get(resourceUrl(addon.manifestUrl, "stream", type, videoId))
                    if (!response.status.isSuccess()) {
                        throw ServerRequestException(
                            "Stream request returned HTTP ${response.status.value}",
                            response.status.value,
                        )
                    }
                    val name = addon.manifest["name"]?.jsonPrimitive?.contentOrNull ?: addon.manifestId
                    response.decodeAddonBody<StreamsResponse>().streams.map { StreamSource(addon.id, name, it) }
                }
                if (debugLogging) {
                    val failure = result.exceptionOrNull()
                    val status = (failure as? ServerRequestException)?.statusCode?.let { " status=$it" }.orEmpty()
                    LifecycleDiagnostics.event(
                        "streams.addon",
                        "addon=${addon.manifestId} outcome=${if (failure == null) "success" else "failure"}$status durationMs=${started.elapsedNow().inWholeMilliseconds}",
                    )
                }
                result
            }
        }.map { it.await() }
        val streams = results.flatMap { it.getOrDefault(emptyList()) }
        if (streams.isEmpty() && results.isNotEmpty() && results.all { it.isFailure }) {
            val reason = results.firstNotNullOfOrNull { it.exceptionOrNull()?.message }
            throw ServerRequestException(reason ?: "Every installed add-on failed to load streams")
        }
        streams
    }

    suspend fun loadSubtitles(addons: List<InstalledAddonSummary>, type: String, videoId: String): List<SubtitleItem> = coroutineScope {
        addons.filter { it.enabled && it.supportsResource("subtitles", type, videoId) }.map { addon ->
            async {
                runCatching {
                    val response = client.get(resourceUrl(addon.manifestUrl, "subtitles", type, videoId))
                    if (!response.status.isSuccess()) error("subtitle request failed")
                    val addonName = addon.manifest["name"]?.jsonPrimitive?.contentOrNull ?: addon.manifestId
                    response.decodeAddonBody<SubtitlesResponse>().subtitles.map { it.copy(addonName = addonName) }
                }.getOrDefault(emptyList())
            }
        }.flatMap { it.await() }.distinctBy(SubtitleItem::url)
    }

    suspend fun searchCatalogs(addons: List<InstalledAddonSummary>, query: String): List<HomeCatalog> = coroutineScope {
        val requests = addons.filter { it.enabled }.flatMap { addon ->
            addon.manifest["catalogs"]?.jsonArray.orEmpty().mapNotNull { it as? JsonObject }
                .filter { catalog ->
                    catalog["extra"]?.jsonArray.orEmpty().any { extra ->
                        (extra as? JsonObject)?.get("name")?.jsonPrimitive?.contentOrNull == "search"
                    }
                }
                .mapNotNull { catalog ->
                    val type = catalog["type"]?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
                    val id = catalog["id"]?.jsonPrimitive?.contentOrNull ?: return@mapNotNull null
                    val name = catalog["name"]?.jsonPrimitive?.contentOrNull ?: id.replaceFirstChar(Char::uppercase)
                    SearchCatalogRequest(addon, type, id, name)
                }
        }.map { (addon, type, id, catalogName) ->
            async {
                runCatching {
                    val url = resourceUrl(addon.manifestUrl, "catalog", type, id, "search", query)
                    val response = client.get(url)
                    if (!response.status.isSuccess()) error("search failed")
                    val addonName = addon.manifest["name"]?.jsonPrimitive?.contentOrNull ?: addon.manifestId
                    val typeLabel = when (type.lowercase()) { "movie" -> "Movies"; "series" -> "Series"; else -> type.replaceFirstChar(Char::uppercase) }
                    HomeCatalog(
                        key = "search:${addon.id}:$type:$id",
                        title = "$catalogName · $typeLabel",
                        items = response.decodeAddonBody<CatalogResponse>().metas.distinctBy { "${it.type}:${it.id}" },
                        addonId = addon.id,
                        type = type,
                        catalogId = id,
                        source = addonName,
                    )
                }.getOrNull()
            }
        }
        requests.mapNotNull { it.await() }.filter { it.items.isNotEmpty() }
    }

    suspend fun loadCatalog(
        catalog: DiscoverCatalog,
        genre: String? = null,
        skip: Int = 0,
    ): List<CatalogItem> = loadCatalog(catalog.manifestUrl, catalog.type, catalog.id, catalog.name, genre, skip)

    /** [home] is set for a row on Home, whose requests take turns and may take longer. */
    internal suspend fun loadCatalog(
        manifestUrl: String,
        type: String,
        id: String,
        name: String,
        genre: String?,
        skip: Int,
        home: HomeRequests? = null,
    ): List<CatalogItem> {
        val extras = buildList {
            genre?.let { add("genre" to it) }
            if (skip > 0) add("skip" to skip.toString())
        }
        val response = catalogResponse(resourceUrl(manifestUrl, "catalog", type, id, extras), home)
        if (!response.status.isSuccess()) {
            throw ServerRequestException("$name returned HTTP ${response.status.value}", response.status.value)
        }
        return response.decodeAddonBody<CatalogResponse>().metas
    }

    private suspend fun catalogResponse(url: String, home: HomeRequests?): HttpResponse =
        home.turn(url) { client.get(url) { if (home != null) homeCatalogTimeout() } }

    private fun resourceUrl(
        manifestUrl: String,
        resource: String,
        type: String,
        id: String,
        extraName: String? = null,
        extraValue: String? = null,
    ): String = resourceUrl(
        manifestUrl,
        resource,
        type,
        id,
        if (extraName != null && extraValue != null) listOf(extraName to extraValue) else emptyList(),
    )

    private fun resourceUrl(
        manifestUrl: String,
        resource: String,
        type: String,
        id: String,
        extras: List<Pair<String, String>>,
    ): String = coreValue(buildJsonObject {
        put("type", "buildResourceUrl")
        put("manifestUrl", manifestUrl)
        put("resource", resource)
        put("mediaType", type)
        put("id", id)
        put("extras", JsonArray(extras.map { (name, value) ->
            buildJsonObject { put("name", name); put("value", value) }
        }))
    }).jsonPrimitive.content

    suspend fun generateRecoveryCodes(baseUrl: String, token: String): List<String> {
        val response = client.post("$baseUrl/v1/auth/recovery-codes") { bearerAuth(token) }
        if (!response.status.isSuccess()) {
            throw ServerRequestException(
                "Recovery-code generation returned HTTP ${response.status.value}",
                response.status.value,
            )
        }
        return response.body<RecoveryCodesResponse>().codes
    }

    suspend fun authenticationMethods(baseUrl: String, token: String): AuthenticationMethods {
        val response = client.get("$baseUrl/v1/auth/methods") { bearerAuth(token) }
        if (!response.status.isSuccess()) throw ServerRequestException("Unable to load authentication methods", response.status.value)
        return response.body()
    }

    suspend fun setPasswordMode(baseUrl: String, token: String, enabled: Boolean, password: String? = null, currentPassword: String? = null): Boolean {
        val response = client.put("$baseUrl/v1/auth/password-mode") {
            bearerAuth(token)
            contentType(ContentType.Application.Json)
            setBody(buildJsonObject {
                put("enabled", enabled)
                password?.let { put("password", it) }
                currentPassword?.let { put("currentPassword", it) }
            })
        }
        if (!response.status.isSuccess()) throw ServerRequestException(response.bodyAsText().takeIf(String::isNotBlank) ?: "Unable to update password", response.status.value)
        return response.body<PasswordModeResponse>().passwordEnabled
    }

    suspend fun startMobileAuth(baseUrl: String, challenge: String): MobileAuthStart {
        val response = client.post("$baseUrl/v1/auth/mobile/start") {
            contentType(ContentType.Application.Json)
            setBody(
                buildJsonObject {
                    put("callbackUrl", "conduit://oauth/callback")
                    put("codeChallenge", challenge)
                },
            )
        }
        if (!response.status.isSuccess()) {
            throw ServerRequestException("OAuth start returned HTTP ${response.status.value}")
        }
        return response.body()
    }

    suspend fun exchangeMobileAuth(
        baseUrl: String,
        requestId: String,
        code: String,
        verifier: String,
    ): MobileAuthExchange {
        val response = client.post("$baseUrl/v1/auth/mobile/exchange") {
            contentType(ContentType.Application.Json)
            setBody(
                buildJsonObject {
                    put("requestId", requestId)
                    put("code", code)
                    put("verifier", verifier)
                },
            )
        }
        if (!response.status.isSuccess()) {
            throw ServerRequestException("OAuth exchange was rejected", response.status.value)
        }
        return response.body()
    }

    suspend fun startTvAuth(baseUrl: String, challenge: String): TvAuthStart {
        val response = client.post("$baseUrl/v1/auth/tv/start") {
            contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("codeChallenge", challenge) })
        }
        if (response.status.value == 404) throw ServerRequestException("This server does not support phone sign-in yet", 404)
        if (!response.status.isSuccess()) throw ServerRequestException("Phone sign-in returned HTTP ${response.status.value}", response.status.value)
        return response.body()
    }

    /** Returns null while the request still waits for approval on the phone. */
    suspend fun exchangeTvAuth(baseUrl: String, requestId: String, verifier: String): MobileAuthExchange? {
        val response = client.post("$baseUrl/v1/auth/tv/exchange") {
            contentType(ContentType.Application.Json)
            setBody(buildJsonObject { put("requestId", requestId); put("verifier", verifier) })
        }
        if (!response.status.isSuccess()) throw ServerRequestException("This sign-in request expired", response.status.value)
        val exchange = response.body<TvAuthExchange>()
        val token = exchange.token ?: return null
        return MobileAuthExchange(token, exchange.expiresAt.orEmpty())
    }

    fun close() = client.close()
}

@Serializable
data class WatchPartyTicket(val ticket: String, val expiresAt: String, val socketPath: String)

@Serializable
private data class WatchPartyMediaUpdate(val profileId: String, val media: WatchPartyMedia?)

private suspend fun partyError(response: io.ktor.client.statement.HttpResponse, fallback: String) = ServerRequestException(response.bodyAsText().ifBlank { fallback }, response.status.value)

expect fun createPlatformHttpClient(): HttpClient
