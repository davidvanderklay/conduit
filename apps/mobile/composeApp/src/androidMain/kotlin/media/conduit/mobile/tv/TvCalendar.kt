package media.conduit.mobile.tv

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import java.time.LocalDate
import java.time.format.DateTimeFormatter
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import media.conduit.mobile.MobileCalendarRelease
import media.conduit.mobile.PlatformBackHandler
import media.conduit.mobile.TvShellModel
import media.conduit.mobile.account.LibraryItemSummary
import media.conduit.mobile.asCatalogItem
import media.conduit.mobile.buildMobileCalendarReleases
import media.conduit.mobile.foundation.AppAction
import media.conduit.mobile.foundation.AppDestination
import media.conduit.mobile.rated
import media.conduit.mobile.rememberAllowed
import media.conduit.mobile.rememberWatchMetadataCache
import media.conduit.mobile.requestFocusWhenReady

/** How far back the list reaches, for episodes that came out while the TV was off. */
private const val RecentDays = 14L

/** Releases from library titles as one list by date, because a month grid takes a press for every day crossed. */
@Composable
internal fun TvCalendar(model: TvShellModel, memory: TvFocusMemory, active: Boolean) {
    val snapshot = model.sync.snapshot
    val metadataCache = rememberWatchMetadataCache(model.api, snapshot?.addons.orEmpty())
    val library = rememberAllowed(snapshot?.library.orEmpty(), LibraryItemSummary::rated).items
    var releases by remember(snapshot?.profileId) { mutableStateOf<List<MobileCalendarRelease>?>(null) }
    val today = remember { LocalDate.now() }
    PlatformBackHandler(enabled = active, onBack = { model.dispatch(AppAction.Navigate(AppDestination.Library)) })
    LaunchedEffect(snapshot == null, library, metadataCache) {
        if (snapshot == null) return@LaunchedEffect
        coroutineScope { library.forEach { launch { metadataCache.load(it.asCatalogItem(), includeMovies = true) } } }
        val earliest = today.minusDays(RecentDays).toString()
        releases = buildMobileCalendarReleases(
            library.mapNotNull { saved -> metadataCache.metadataFor(saved.asCatalogItem())?.let { saved to it } },
        ).filter { it.date >= earliest }
    }
    val days = remember(releases) { releases.orEmpty().groupBy(MobileCalendarRelease::date).toList() }
    val listState = rememberLazyListState()
    LaunchedEffect(days.isNotEmpty()) {
        if (days.isEmpty() || memory.key != null) return@LaunchedEffect
        // Opens on today or the next release. Each day is a heading followed by its rows.
        val next = days.indexOfFirst { it.first >= today.toString() }.takeIf { it >= 0 } ?: days.lastIndex
        listState.scrollToItem(days.take(next).sumOf { it.second.size + 1 })
        memory.key = days[next].second.first().key
        memory.requester.requestFocusWhenReady()
    }
    TvPage("Calendar") {
        when {
            releases == null -> TvEmptyState("Loading…")
            days.isEmpty() -> TvEmptyState("No upcoming releases from titles in your library.")
            else -> LazyColumn(
                state = listState,
                verticalArrangement = Arrangement.spacedBy(4.dp),
                contentPadding = PaddingValues(bottom = 60.dp),
            ) {
                days.forEach { (date, onDate) ->
                    item(key = date) {
                        val past = date < today.toString()
                        TvSectionLabel(
                            calendarDayLabel(LocalDate.parse(date), today),
                            Modifier.padding(top = 10.dp, bottom = 2.dp),
                            color = if (past) TvColors.Dim else TvColors.AmberSoft,
                        )
                    }
                    items(onDate, key = MobileCalendarRelease::key) { release ->
                        TvFocusable(
                            onClick = { model.onOpenMedia(release.item, release.videoId) },
                            modifier = Modifier.fillMaxWidth().tvRememberFocus(memory, release.key),
                        ) {
                            Row(Modifier.padding(7.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                                Box(Modifier.width(96.dp).aspectRatio(16f / 9f).clip(RoundedCornerShape(8.dp)).background(MaterialTheme.colorScheme.surfaceContainerLow)) {
                                    AsyncImage(release.image, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                                }
                                Column(Modifier.weight(1f)) {
                                    Text(release.title, color = Color.White, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text(release.subtitle, color = TvColors.Muted, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

internal fun calendarDayLabel(date: LocalDate, today: LocalDate): String = when (date) {
    today.minusDays(1) -> "Yesterday"
    today -> "Today"
    today.plusDays(1) -> "Tomorrow"
    else -> date.format(DateTimeFormatter.ofPattern(if (date.year == today.year) "EEEE, MMMM d" else "EEEE, MMMM d, yyyy"))
}
