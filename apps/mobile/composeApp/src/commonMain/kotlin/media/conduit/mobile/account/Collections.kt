package media.conduit.mobile.account

import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.put
import media.conduit.mobile.ProtocolJson
import media.conduit.mobile.coreValue

private const val CollectionsAddon = "conduit.collections"
internal const val CollectionType = "collection"

/** A row a profile puts together. [sources] stay as they came, so saving keeps kinds only a newer version knows. */
@Serializable
data class MediaCollection(val id: String, val name: String, val sources: List<JsonObject> = emptyList())

private fun JsonObject.text(key: String): String? = (get(key) as? JsonPrimitive)?.contentOrNull

/** The kinds of lists on TMDB, and what to call them. */
internal val TmdbLists = linkedMapOf("franchise" to "Franchise", "person" to "Person", "network" to "Network")

/** A franchise, person, or network on TMDB. [detail] tells lists with the same name apart. */
@Serializable
internal data class TmdbList(val id: String, val name: String, val detail: String? = null, val image: String? = null) {
    fun asCollectionSource(type: String): JsonObject = buildJsonObject {
        put("kind", "tmdb")
        put("type", type)
        put("id", id)
        put("name", name)
    }
}

@Serializable
internal data class TmdbListsResponse(val lists: List<TmdbList>)

internal fun CatalogItem.asCollectionSource(): JsonObject = buildJsonObject {
    put("kind", "title")
    put("type", type)
    put("id", id)
    put("name", name)
    poster?.let { put("poster", it) }
}

internal fun JsonObject.isTitle(item: CatalogItem? = null): Boolean =
    text("kind") == "title" && (item == null || text("type") == item.type && text("id") == item.id)

/**
 * Offers collections as the catalogs of one more add-on, so Home and Discover treat both the same.
 * Each of its catalogs carries the collection's sources.
 */
internal fun List<InstalledAddonSummary>.withCollections(collections: List<MediaCollection>?): List<InstalledAddonSummary> {
    if (collections.isNullOrEmpty()) return this
    val catalogs = collections.map { collection ->
        buildJsonObject {
            put("id", collection.id)
            put("type", CollectionType)
            put("name", collection.name)
            put("sources", JsonArray(collection.sources))
        }
    }
    return this + InstalledAddonSummary(
        id = CollectionsAddon,
        manifestId = CollectionsAddon,
        manifestUrl = "",
        manifest = buildJsonObject { put("name", "Collection"); put("catalogs", JsonArray(catalogs)) },
        position = size,
        enabled = true,
    )
}

/** What a catalog from [withCollections] is made of, or null for an add-on's own catalog. */
internal fun InstalledAddonSummary.collectionSources(catalog: JsonObject): List<JsonObject>? =
    if (id == CollectionsAddon) (catalog["sources"] as? JsonArray).orEmpty().mapNotNull { it as? JsonObject } else null

/** A catalog that can be put into a collection. */
internal class CollectionCatalog(val label: String, val addonName: String, val genres: List<String?>, private val manifestId: String, private val catalog: DiscoverCatalog) {
    fun source(genre: String?): JsonObject = buildJsonObject {
        put("kind", "catalog")
        put("addon", manifestId)
        put("type", catalog.type)
        put("id", catalog.id)
        genre?.let { put("genre", it) }
    }
}

/** A second install of the same add-on repeats the first one's catalogs, so it is skipped. */
internal fun collectionCatalogs(addons: List<InstalledAddonSummary>): List<CollectionCatalog> =
    addons.filter { it.enabled }.distinctBy { it.manifestId }.flatMap { addon ->
        discoverCatalogs(listOf(addon)).map { catalog ->
            CollectionCatalog(
                label = formatCatalogTitle(catalog.name, catalog.type),
                addonName = catalog.addonName,
                genres = if (catalog.genreRequired) catalog.genres else listOf(null) + catalog.genres,
                manifestId = addon.manifestId,
                catalog = catalog,
            )
        }
    }

/** What to call a source, and where it is from. */
internal fun collectionSourceLabel(source: JsonObject, addons: List<InstalledAddonSummary>): Pair<String, String> {
    if (source.isTitle()) return source.text("name").orEmpty() to "Title"
    if (source.text("kind") == "tmdb") return source.text("name").orEmpty() to source.text("type").orEmpty().let { TmdbLists[it] ?: it }
    if (source.text("kind") != "catalog") return "Unknown source" to "Update conduit to see what this is"
    val type = source.text("type").orEmpty()
    val id = source.text("id").orEmpty()
    val addon = addons.firstOrNull { it.manifestId == source.text("addon") }
        ?: return formatCatalogTitle(id, type) to "${source.text("addon")} is not installed"
    val catalog = discoverCatalogs(listOf(addon.copy(enabled = true))).firstOrNull { it.type == type && it.id == id }
    val title = formatCatalogTitle(catalog?.name ?: id, type)
    return listOfNotNull(title, source.text("genre")).joinToString(" · ") to (addon.manifest.text("name") ?: addon.manifestId)
}

internal fun collectionSummary(collection: MediaCollection): String {
    val titles = collection.sources.count { it.isTitle() }
    val lists = collection.sources.count { it.text("kind") == "tmdb" }
    // Sources only a newer version knows count as catalogs.
    return listOf(collection.sources.size - titles - lists to "catalog", lists to "TMDB list", titles to "title")
        .filter { (count) -> count > 0 }
        .joinToString(" · ") { (count, name) -> if (count == 1) "1 $name" else "$count ${name}s" }
        .ifEmpty { "Empty" }
}

/** One page of a collection, and the titles each source has sent so far. That is null for a source that has ended. */
internal class CollectionPage(val items: List<CatalogItem>, val next: List<List<String>?>)

private val CatalogItem.key get() = "$type:$id"

/**
 * Sources whose add-on is missing are left out, and so is one that fails unless nothing else is there.
 * [home] is set for a row on Home. Each source takes its own turn there, and the collection itself takes none.
 */
internal suspend fun ConduitApi.loadCollection(
    addons: List<InstalledAddonSummary>,
    sources: List<JsonObject>,
    cursor: List<List<String>?> = sources.map { emptyList() },
    home: HomeRequests? = null,
): CollectionPage {
    val answers = coroutineScope {
        sources.zip(cursor).map { (source, sent) ->
            async { runCatching { if (sent == null) emptyList() else loadCollectionSource(addons, source, sent.size, home) } }
        }.awaitAll()
    }
    val pages = answers.map { it.getOrDefault(emptyList()) }
    if (pages.all { it.isEmpty() }) answers.firstNotNullOfOrNull { it.exceptionOrNull() }?.let { throw it }
    val merged = coreValue(buildJsonObject {
        put("type", "mergeCollection")
        put("sources", ProtocolJson.encodeToJsonElement(pages))
    })
    return CollectionPage(
        items = ProtocolJson.decodeFromJsonElement(merged),
        next = pages.indices.map { index ->
            val sent = cursor[index]?.takeUnless { sources[index].isTitle() } ?: return@map null
            // An add-on without pages sends the same titles again.
            val known = sent.toSet()
            val keys = pages[index].map { it.key }
            if (keys.all { it in known }) null else sent + keys
        },
    )
}

private suspend fun ConduitApi.loadCollectionSource(
    addons: List<InstalledAddonSummary>,
    source: JsonObject,
    skip: Int,
    home: HomeRequests?,
): List<CatalogItem> {
    val type = source.text("type") ?: return emptyList()
    val id = source.text("id") ?: return emptyList()
    return when (source.text("kind")) {
        "title" -> listOf(CatalogItem(id = id, type = type, name = source.text("name").orEmpty(), poster = source.text("poster")))
        "catalog" -> {
            val addon = addons.firstOrNull { it.enabled && it.manifestId == source.text("addon") } ?: return emptyList()
            loadCatalog(addon.manifestUrl, type, id, name = id, genre = source.text("genre"), skip = skip, home = home)
        }
        "tmdb" -> loadTmdbTitles(type, id, skip, home)
        else -> emptyList()
    }
}

/** Loads one Discover catalog page by page, whether it is an add-on's or a collection. */
internal class CatalogPages(
    private val api: ConduitApi,
    private val addons: List<InstalledAddonSummary>,
    private val catalog: DiscoverCatalog,
    private val genre: String?,
) {
    private val known = mutableSetOf<String>()
    private var next: List<List<String>?> = catalog.sources.orEmpty().map { emptyList() }
    var hasMore = true
        private set

    /** The next titles that were not on an earlier page. There are none only at the end. */
    suspend fun load(): List<CatalogItem> {
        while (true) {
            val sources = catalog.sources
            val page = if (sources == null) {
                api.loadCatalog(catalog, genre, known.size).also { items -> hasMore = items.any { it.key !in known } }
            } else {
                val page = api.loadCollection(addons, sources, next)
                next = page.next
                hasMore = next.any { it != null }
                page.items
            }
            val new = page.filter { known.add(it.key) }
            if (new.isNotEmpty() || !hasMore) return new
        }
    }
}
