package media.conduit.mobile

import media.conduit.mobile.account.LibraryItemSummary
import media.conduit.mobile.account.ProgressIndex
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray

internal enum class LibrarySort(val label: String) {
    LastWatched("By last watched"),
    Name("By name"),
    NameDescending("By name descending"),
    Watched("By watched"),
    NotWatched("By not watched"),
}

/**
 * Orders the library for display. Rust refuses messages over 1 MiB, which a long history passes, so it
 * gets only the newest row of each saved title and only the fields it orders by. The watched sorts are
 * the last-watched order split by whether each title is complete.
 */
internal fun orderLibraryItems(
    items: List<LibraryItemSummary>,
    history: ProgressIndex,
    sort: LibrarySort,
    episodeIds: (LibraryItemSummary) -> List<String> = { emptyList() },
): List<LibraryItemSummary> {
    val coreSort = when (sort) {
        LibrarySort.LastWatched, LibrarySort.Watched, LibrarySort.NotWatched -> "last-watched"
        LibrarySort.Name -> "name"
        LibrarySort.NameDescending -> "name-desc"
    }
    val ordered = coreValue(buildJsonObject {
        put("type", "orderLibrary")
        putJsonArray("items") {
            items.forEach { item ->
                addJsonObject {
                    put("id", item.id)
                    put("type", item.type)
                    put("name", item.name)
                    put("updatedAt", item.updatedAt)
                }
            }
        }
        putJsonArray("progress") {
            items.mapNotNull { latestProgress(history.forTitle(it.type, it.id)) }.forEach { row ->
                addJsonObject {
                    put("videoId", row.videoId)
                    put("mediaType", row.mediaType)
                    put("mediaId", row.mediaId)
                    put("positionMs", row.positionMs)
                    put("durationMs", row.durationMs)
                    put("watched", row.watched)
                    put("updatedAt", row.updatedAt)
                }
            }
        }
        put("sort", coreSort)
    }).jsonArray.mapNotNull { index -> items.getOrNull(index.jsonPrimitive.content.toInt()) }
    val complete = { item: LibraryItemSummary ->
        posterWatchState(history.forTitle(item.type, item.id), item.asCatalogItem(), episodeIds(item)) == PosterWatchState.Complete
    }
    return when (sort) {
        LibrarySort.Watched -> ordered.partition(complete).let { (watched, rest) -> watched + rest }
        LibrarySort.NotWatched -> ordered.partition(complete).let { (watched, rest) -> rest + watched }
        LibrarySort.LastWatched, LibrarySort.Name, LibrarySort.NameDescending -> ordered
    }
}
