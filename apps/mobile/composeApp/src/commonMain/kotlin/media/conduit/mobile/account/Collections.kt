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
    val catalogs = collection.sources.size - titles
    return listOfNotNull(
        catalogs.takeIf { it > 0 }?.let { if (it == 1) "1 catalog" else "$it catalogs" },
        titles.takeIf { it > 0 }?.let { if (it == 1) "1 title" else "$it titles" },
    ).joinToString(" · ").ifEmpty { "Empty" }
}

/** One page of a collection, and where each source goes on. That is null for a source that has ended. */
internal class CollectionPage(val items: List<CatalogItem>, val next: List<Int?>)

/** Sources whose add-on is missing are left out, and so is one that fails unless nothing else is there. */
internal suspend fun ConduitApi.loadCollection(
    addons: List<InstalledAddonSummary>,
    sources: List<JsonObject>,
    cursor: List<Int?> = sources.map { 0 },
): CollectionPage {
    val answers = coroutineScope {
        sources.zip(cursor).map { (source, skip) ->
            async { runCatching { if (skip == null) emptyList() else loadCollectionSource(addons, source, skip) } }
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
            cursor[index]?.takeIf { pages[index].isNotEmpty() && !sources[index].isTitle() }?.plus(pages[index].size)
        },
    )
}

private suspend fun ConduitApi.loadCollectionSource(addons: List<InstalledAddonSummary>, source: JsonObject, skip: Int): List<CatalogItem> {
    val type = source.text("type") ?: return emptyList()
    val id = source.text("id") ?: return emptyList()
    return when (source.text("kind")) {
        "title" -> listOf(CatalogItem(id = id, type = type, name = source.text("name").orEmpty(), poster = source.text("poster")))
        "catalog" -> {
            val addon = addons.firstOrNull { it.enabled && it.manifestId == source.text("addon") } ?: return emptyList()
            loadCatalog(addon.manifestUrl, type, id, name = id, genre = source.text("genre"), skip = skip)
        }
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
    private var next: List<Int?> = emptyList()

    /** The page after the [shown] titles. */
    suspend fun load(shown: Int = 0): List<CatalogItem> {
        val sources = catalog.sources ?: return api.loadCatalog(catalog, genre, shown)
        val page = api.loadCollection(addons, sources, if (shown == 0) sources.map { 0 } else next)
        next = page.next
        return page.items
    }
}
