package media.conduit.mobile

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlin.time.Clock
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import media.conduit.mobile.account.LibraryItemSummary
import media.conduit.mobile.account.MetaItem
import media.conduit.mobile.account.ProfileSnapshot

internal fun calendarToday(): CalendarDate =
    parseCalendarDate(Clock.System.now().toString().take(10)) ?: CalendarDate(2026, 1, 1)

/** The [library] titles whose metadata could be loaded, or null while they load. Loads only while [active]. */
@Composable
internal fun rememberCalendarTitles(
    snapshot: ProfileSnapshot?,
    library: List<LibraryItemSummary>,
    metadataCache: WatchMetadataCache,
    active: Boolean,
): List<Pair<LibraryItemSummary, MetaItem>>? {
    val key = buildString {
        library.forEach { append("${it.type}:${it.id}:${it.updatedAt}|") }
        snapshot?.addons.orEmpty().forEach { append("${it.id}:${it.enabled}|") }
    }
    var loaded by remember(snapshot?.profileId) {
        mutableStateOf<Pair<String, List<Pair<LibraryItemSummary, MetaItem>>>?>(null)
    }
    LaunchedEffect(active, key, metadataCache, snapshot?.profileId) {
        if (!active || snapshot == null) return@LaunchedEffect
        coroutineScope {
            library.forEach { saved ->
                launch { metadataCache.load(saved.asCatalogItem(), includeMovies = true) }
            }
        }
        loaded = key to library.mapNotNull { saved -> metadataCache.metadataFor(saved.asCatalogItem())?.let { saved to it } }
    }
    return loaded?.takeIf { it.first == key }?.second
}

/** How many titles have a release after [today]. One that is out today is no longer upcoming, as in the calendar. */
internal fun upcomingTitleCount(titles: List<Pair<LibraryItemSummary, MetaItem>>, today: CalendarDate): Int =
    titles.count { title -> buildMobileCalendarReleases(listOf(title)).any { it.date > today.key } }

/** The number of upcoming titles in the profile's library, or null while it is not known. */
@Composable
internal fun rememberUpcomingTitleCount(snapshot: ProfileSnapshot?, metadataCache: WatchMetadataCache, active: Boolean): Int? {
    val allowed = rememberAllowed(snapshot?.library.orEmpty(), LibraryItemSummary::rated)
    val titles = rememberCalendarTitles(snapshot, allowed.items, metadataCache, active)
    val nothingLoaded = titles.isNullOrEmpty() && (allowed.items.isNotEmpty() || allowed.failed)
    val known = titles?.takeUnless { allowed.checking || nothingLoaded }
    val count by produceState<Int?>(null, known) {
        value = known?.let { withContext(Dispatchers.Default) { upcomingTitleCount(it, calendarToday()) } }
    }
    return count.takeIf { known != null }
}
