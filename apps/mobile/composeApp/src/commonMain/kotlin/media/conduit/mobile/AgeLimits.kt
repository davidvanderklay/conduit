package media.conduit.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import media.conduit.mobile.account.*

/** The open profile's age limit, or null without one. */
internal val LocalAgeLimit = staticCompositionLocalOf<AgeLimit?> { null }

/** What is left of a list under the open profile's age limit. */
internal class AllowedTitles<T>(val items: List<T>, val limited: Boolean, val checking: Boolean, val failed: Boolean) {
    /** Why a list that had titles is empty now. */
    val notice: String
        get() = when {
            checking -> "Checking age ratings…"
            failed -> "Age ratings could not be checked. This profile only shows titles with a known rating."
            else -> "Nothing here fits this profile's age limit."
        }
}

internal fun CatalogItem.rated() = RatedTitle(type, id)
internal fun LibraryItemSummary.rated() = RatedTitle(type, id)
internal fun ProgressSummary.rated() = RatedTitle(mediaType, mediaId)

/**
 * Leaves out what the open profile may not see. It filters what is shown, not what is loaded, so that
 * Discover can count titles to ask for the next page. A title stays out until its rating is known.
 */
@Composable
internal fun <T> rememberAllowed(items: List<T>, titleOf: (T) -> RatedTitle): AllowedTitles<T> {
    val limit = LocalAgeLimit.current ?: return AllowedTitles(items, limited = false, checking = false, failed = false)
    val titles = remember(items) { items.map(titleOf) }
    val check = rememberAgeCheck(limit, titles)
    val allowed = remember(limit, items, limit.answers) { items.filterIndexed { index, _ -> limit.allows(titles[index]) } }
    return AllowedTitles(allowed, limited = true, check == AgeCheck.Asking, check == AgeCheck.Failed)
}

/** [rememberAllowed] for rows of titles. A row that ends up empty is left out, and only [perRow] titles of each are checked. */
@Composable
internal fun rememberAllowedRows(rows: List<HomeCatalog>, perRow: Int = Int.MAX_VALUE): AllowedTitles<HomeCatalog> {
    val limit = LocalAgeLimit.current ?: return AllowedTitles(rows, limited = false, checking = false, failed = false)
    val titles = remember(rows) { rows.flatMap { row -> row.items.take(perRow).map(CatalogItem::rated) } }
    val check = rememberAgeCheck(limit, titles)
    val allowed = remember(limit, rows, limit.answers) {
        rows.map { row -> row.copy(items = row.items.take(perRow).filter { limit.allows(it.rated()) }) }.filter { it.items.isNotEmpty() }
    }
    return AllowedTitles(allowed, limited = true, check == AgeCheck.Asking, check == AgeCheck.Failed)
}

/** Home rows are long, and few people scroll one this far. */
internal const val CHECKED_PER_HOME_ROW = 40

private enum class AgeCheck { Asking, Done, Failed }

@Composable
private fun rememberAgeCheck(limit: AgeLimit, titles: List<RatedTitle>): AgeCheck {
    var check by remember(limit, titles) {
        mutableStateOf(if (limit.missing(titles).isEmpty()) AgeCheck.Done else AgeCheck.Asking)
    }
    LaunchedEffect(limit, titles, limit.retries) {
        check = if (limit.check(titles)) AgeCheck.Done else AgeCheck.Failed
    }
    return check
}

/** Keeps Discover from paging through a whole catalog when an age limit hides all it finds. */
internal class AgePaging {
    private var emptyPages by mutableIntStateOf(0)
    val paused get() = emptyPages >= EMPTY_PAGES

    fun loadedPage() { emptyPages++ }
    fun lookFurther() { emptyPages = 0 }

    private companion object { const val EMPTY_PAGES = 3 }
}

/** Starts over whenever [shown] changes, so only pages without an allowed title count. */
@Composable
internal fun rememberAgePaging(pages: Any?, shown: Int): AgePaging = remember(pages, shown) { AgePaging() }

/** Shows a title only when the open profile may see it, however it was opened. */
@Composable
internal fun AgeGate(item: CatalogItem, playbackSession: PlaybackSessionController, onClose: () -> Unit, content: @Composable () -> Unit) {
    val check = rememberAllowed(remember(item.type, item.id) { listOf(item) }, CatalogItem::rated)
    if (check.items.isNotEmpty()) return content()
    val refused = !check.checking
    LaunchedEffect(refused) {
        // The player may already be covering the screen, waiting for this title.
        if (refused && playbackSession.state.targetIdentity?.mediaId == item.id) playbackSession.close()
    }
    PlatformBackHandler(onBack = onClose)
    Column(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).padding(32.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (!refused) {
            LoadingIndicator()
            Text("Checking the age rating…", color = MaterialTheme.colorScheme.onSurfaceVariant)
            return@Column
        }
        Text(
            if (check.failed) "The age rating could not be checked" else "Not available in this profile",
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.SemiBold,
            textAlign = TextAlign.Center,
        )
        Text(
            if (check.failed) "This profile has an age limit. Try again in a moment."
            else "${item.name} is above this profile's age limit, or its rating is not known.",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        val focus = remember { FocusRequester() }
        if (LocalTvPresentation.current != null) LaunchedEffect(Unit) { focus.requestFocusWhenReady() }
        Button(onClick = onClose, modifier = Modifier.focusRequester(focus).focusRing(ButtonDefaults.shape)) { Text("Go back") }
    }
}

/** Ends playback that goes on outside the details, as in the mini player, when a changed limit rules the title out. */
@Composable
internal fun CloseWhenRefused(playing: PlaybackIdentity, playbackSession: PlaybackSessionController) {
    val title = remember(playing) { RatedTitle(playing.mediaType, playing.mediaId) }
    val check = rememberAllowed(remember(title) { listOf(title) }) { it }
    val refused = check.items.isEmpty() && (!check.checking || LocalAgeLimit.current?.refuses(title) == true)
    LaunchedEffect(refused) { if (refused) playbackSession.close() }
}

internal const val AGE_LIMIT_DESCRIPTION = "Hides titles rated above it, and titles without a known rating."
internal const val AGE_LIMIT_UNAVAILABLE = "Not available on this server, because it can't look up age ratings. All titles are shown."

/** The limits to choose from. A kids profile always has one. */
internal fun ageLimitOptions(kids: Boolean): List<Pair<Int?, String>> =
    if (kids) RATING_LIMITS else listOf(null to "No limit") + RATING_LIMITS

/** The highest rating a profile may see. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AgeLimitField(limit: Int?, kids: Boolean, available: Boolean, onChange: (Int?) -> Unit) {
    Column {
        Text("Age limit", fontWeight = FontWeight.Medium)
        Text(if (available) AGE_LIMIT_DESCRIPTION else AGE_LIMIT_UNAVAILABLE, color = MaterialTheme.colorScheme.onSurfaceVariant)
        if (available) FlowRow(Modifier.padding(top = 10.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            ageLimitOptions(kids).forEach { (value, label) ->
                ConduitChip(label, value == limit) { onChange(value) }
            }
        }
    }
}
