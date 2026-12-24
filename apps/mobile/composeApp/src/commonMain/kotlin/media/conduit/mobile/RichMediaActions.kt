package media.conduit.mobile

import androidx.compose.foundation.focusGroup
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import coil3.compose.AsyncImage
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import media.conduit.mobile.foundation.rememberAppLifecycleEvents
import kotlin.time.Clock
import media.conduit.mobile.account.*

internal enum class MediaActionContext { Browse, Library, Continue, History, Episode, Season }

internal data class MediaActionTarget(
    val item: CatalogItem,
    val context: MediaActionContext,
    val progress: ProgressSummary? = null,
    val video: VideoItem? = null,
    val canPlay: Boolean = true,
    val season: Int? = null,
    val videos: List<VideoItem> = emptyList(),
)

internal fun LibraryItemSummary.asCatalogItem() = CatalogItem(
    id = id,
    type = type,
    name = name,
    poster = poster,
    background = background,
    description = description,
    releaseInfo = releaseInfo,
)

internal fun MetaItem.asCatalogItem() = CatalogItem(
    id = id,
    type = type,
    name = name,
    poster = poster,
    background = background,
    description = description,
    releaseInfo = releaseInfo,
    logo = logo,
    imdbRating = imdbRating,
)

internal class WatchMetadataCache(
    private val api: ConduitApi,
    private val addons: List<InstalledAddonSummary>,
) {
    private val requests = Semaphore(4)
    /** Loads in progress, by [titleKey]. Each completes with false when its caller was cancelled partway. */
    private val loading = mutableMapOf<String, CompletableDeferred<Boolean>>()
    private val metadata = mutableStateMapOf<String, MetaItem>()

    /** Everything loaded so far, by [titleKey]. */
    val loaded: Map<String, MetaItem> get() = metadata.toMap()
    private val loadedAt = mutableMapOf<String, Long>()

    /**
     * Loads a title unless it is fresh. Callers for the same title share one load. If the card that
     * started it scrolls away, another card still waiting for that title takes over.
     */
    suspend fun load(item: CatalogItem, includeMovies: Boolean = false) {
        val key = titleKey(item.type, item.id)
        val fresh = Clock.System.now().toEpochMilliseconds() - (loadedAt[key] ?: 0L) < 300_000L
        if ((item.type != "series" && !includeMovies) || fresh) return
        while (true) {
            val current = loading[key] ?: break
            if (current.await()) return
        }
        val result = CompletableDeferred<Boolean>()
        loading[key] = result
        var finished = false
        try {
            requests.withPermit {
                repeat(3) { attempt ->
                    val loaded = try {
                        api.loadMeta(addons, item.type, item.id, refresh = true)
                    } catch (error: Exception) {
                        if (error is CancellationException) throw error
                        null
                    }
                    if (loaded != null) {
                        metadata[key] = loaded
                        loadedAt[key] = Clock.System.now().toEpochMilliseconds()
                        return@withPermit
                    }
                    if (attempt < 2) delay(400L * (attempt + 1))
                }
            }
            finished = true
        } finally {
            loading.remove(key)
            result.complete(finished)
        }
    }

    fun metadataFor(item: CatalogItem): MetaItem? = metadata[titleKey(item.type, item.id)]

    fun videosFor(item: CatalogItem): List<VideoItem> = metadataFor(item)?.videos.orEmpty()
}

/**
 * The Continue Watching row, worked out off the UI thread once per data change. Null until the first
 * result, which callers must not present as an empty row. [cache] can outlive the screen, so coming
 * back to it shows the last row at once.
 *
 * Keeps metadata work outside visible cards so hidden series can return.
 */
@Composable
internal fun rememberVisibleContinueWatching(
    snapshot: ProfileSnapshot?,
    metadataCache: WatchMetadataCache,
    active: Boolean,
    offline: Boolean = false,
    cache: HomeScreenCache = remember(snapshot?.profileId) { HomeScreenCache() },
): List<ContinueWatchingEntry>? {
    val entries = cache.continueWatching
    var titles by remember { mutableStateOf<List<ProgressSummary>>(emptyList()) }
    var now by remember { mutableStateOf(Clock.System.now()) }
    var recovery by remember { mutableIntStateOf(0) }
    var appActive by remember { mutableStateOf(false) }
    rememberAppLifecycleEvents(
        onForeground = { recovery++ },
        onConnectivityRecovered = { recovery++ },
        onActiveChanged = { appActive = it },
    )
    // Every snapshot has its own index, so this key changes with the snapshot without comparing its history.
    LaunchedEffect(snapshot?.progressIndex, metadataCache, entries) {
        if (snapshot == null) {
            titles = emptyList()
            entries.value = null
            return@LaunchedEffect
        }
        val grouped = withContext(Dispatchers.Default) { groupContinueWatching(snapshot.continueWatching) }
        titles = grouped
        snapshotFlow { now to metadataCache.loaded }.collect { (now, metadata) ->
            val previous = entries.value.orEmpty()
            entries.value = withContext(Dispatchers.Default) {
                continueWatchingEntries(grouped, snapshot.progressIndex, metadata, now, previous, cache.pictures)
            }
        }
    }
    LaunchedEffect(titles, metadataCache, active, appActive, offline, recovery) {
        if (!active || !appActive) return@LaunchedEffect
        while (true) {
            now = Clock.System.now()
            if (!offline) coroutineScope {
                titles.filter { it.mediaType == "series" }.forEach { progress ->
                    launch { metadataCache.load(CatalogItem(progress.mediaId, progress.mediaType, progress.name)) }
                }
            }
            delay(60_000L)
        }
    }
    val current = entries.value
    LaunchedEffect(current, cache) {
        // Titles load one by one.
        delay(1_000L)
        current?.let { cache.keepPictures(it) }
    }
    val allowed = rememberAllowed(current.orEmpty()) { it.progress.rated() }.items
    return remember(current, allowed) {
        if (current == null) null else allowed.filter { it.presentation.kind != ContinueWatchingKind.Completed }
    }
}

/** [posterWatches] for the titles a screen shows, worked out off the UI thread once per data change. */
@Composable
internal fun rememberPosterWatches(
    items: List<CatalogItem>,
    snapshot: ProfileSnapshot?,
    metadataCache: WatchMetadataCache,
): Map<String, PosterWatch> {
    val watches = remember(snapshot?.profileId) { mutableStateOf(emptyMap<String, PosterWatch>()) }
    val today = Clock.System.now().toString().take(10)
    LaunchedEffect(snapshot?.progressIndex, items, metadataCache, today) {
        val index = snapshot?.progressIndex ?: return@LaunchedEffect
        snapshotFlow { metadataCache.loaded }.collect { metadata ->
            val previous = watches.value
            watches.value = withContext(Dispatchers.Default) { posterWatches(items, index, metadata, today, previous) }
        }
    }
    return watches.value
}

internal fun progressDisplayTitle(progress: ProgressSummary, metadataName: String? = null): String =
    metadataName?.takeIf(String::isNotBlank)
        ?: progress.name.substringBefore("  ·  ").substringBefore(" · ").trim()

@Composable
internal fun rememberWatchMetadataCache(
    api: ConduitApi,
    addons: List<InstalledAddonSummary>,
): WatchMetadataCache = remember(api, addons) { WatchMetadataCache(api, addons) }

/**
 * Fills a wide card with the episode's image, then the show's background, then its cover. Moves to the
 * next one when an image fails to load. Covers are shown whole over a dimmed copy, never cropped.
 */
@Composable
private fun BoxScope.WideArtwork(title: String, picture: String?, metadata: MetaItem?, poster: String?) {
    val sources = listOfNotNull(
        picture?.let { it to ContentScale.Crop },
        metadata?.background?.let { it to ContentScale.Crop },
        metadata?.poster?.let { it to ContentScale.Fit },
        poster?.let { it to ContentScale.Fit },
    ).distinct()
    var sourceIndex by remember(sources) { mutableIntStateOf(0) }
    val artwork = sources.getOrNull(sourceIndex)
    PictureFade(artwork, Modifier.fillMaxSize()) { (url, scale), onLoaded ->
        val whole = scale == ContentScale.Fit
        if (whole) AsyncImage(
            model = url,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            alpha = .38f,
            modifier = Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surfaceVariant),
        )
        AsyncImage(
            model = url,
            contentDescription = title,
            contentScale = scale,
            modifier = Modifier.fillMaxSize(),
            onSuccess = onLoaded,
            onError = { sourceIndex += 1 },
        )
    }
    if (artwork == null) {
        Text(
            title.take(1),
            modifier = Modifier.align(Alignment.Center),
            style = MaterialTheme.typography.displayMedium,
            color = Color.White.copy(alpha = .24f),
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun ContinueWatchingCard(
    entry: ContinueWatchingEntry,
    onClick: () -> Unit,
    onActions: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val progress = entry.progress
    val metadata = entry.metadata
    val presentation = entry.presentation
    val displayTitle = entry.item.name
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val cardScale by animateFloatAsState(if (pressed) .98f else 1f, label = "continue-card-press")
    PreloadOnPress(entry.item, interaction)
    val haptics = LocalHapticFeedback.current
    val video = presentation.video
    val badge = continueWatchingBadgeLabel(progress, presentation, metadataReady = progress.mediaType != "series" || metadata != null)
    val season = video?.season ?: progress.season
    val episode = video?.episode ?: progress.episode
    val episodeTitle = video?.title ?: video?.name ?: progress.videoTitle

    Box(
        modifier.scale(cardScale).aspectRatio(16f / 9f).clip(RoundedCornerShape(12.dp))
            .background(MaterialTheme.colorScheme.surfaceVariant)
            .combinedClickable(
                interactionSource = interaction,
                indication = null,
                onClickLabel = when (presentation.kind) {
                    ContinueWatchingKind.InProgress -> "Resume $displayTitle"
                    ContinueWatchingKind.NewEpisode -> "Play the new episode of $displayTitle"
                    ContinueWatchingKind.NextUp -> "Play the next episode of $displayTitle"
                    ContinueWatchingKind.Scheduled -> "View $displayTitle, next episode ${presentation.label}"
                    ContinueWatchingKind.CaughtUp -> "View $displayTitle, caught up"
                    ContinueWatchingKind.Completed -> "View $displayTitle, watched"
                },
                onLongClickLabel = "More actions for $displayTitle",
                onClick = onClick,
                onLongClick = {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    onActions()
                },
            ),
    ) {
        WideArtwork(displayTitle, entry.picture, metadata, entry.item.poster)
        Box(
            Modifier.fillMaxSize().background(
                Brush.verticalGradient(
                    listOf(Color.Transparent, Color.Black.copy(alpha = .12f), Color.Black.copy(alpha = .9f)),
                ),
            ),
        )
        Surface(
            modifier = Modifier.align(Alignment.TopEnd).padding(7.dp),
            shape = RoundedCornerShape(8.dp),
            color = if (presentation.kind == ContinueWatchingKind.NewEpisode) {
                Color(0xFF1D5DDD)
            } else {
                Color.Black.copy(alpha = .82f)
            },
            contentColor = Color.White,
            shadowElevation = 5.dp,
        ) {
            Text(
                badge,
                modifier = Modifier.padding(horizontal = 8.dp, vertical = 5.dp),
                style = MaterialTheme.typography.labelSmall,
                fontWeight = FontWeight.Bold,
            )
        }
        Column(
            modifier = Modifier.align(Alignment.BottomStart).padding(start = 10.dp, end = 10.dp, bottom = 9.dp),
            verticalArrangement = Arrangement.spacedBy(1.dp),
        ) {
            if (progress.mediaType == "series" && season != null && episode != null) {
                Text(
                    "S$season E$episode",
                    color = Color.White,
                    style = MaterialTheme.typography.labelMedium,
                    fontWeight = FontWeight.Bold,
                )
            }
            Text(
                displayTitle,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                color = Color.White,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Bold,
            )
            episodeTitle?.let {
                Text(
                    it,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    color = Color.White.copy(alpha = .72f),
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        if (presentation.kind == ContinueWatchingKind.InProgress) {
            ProgressRail(progress, Modifier.align(Alignment.BottomCenter))
        }
    }
}

/** Whether posters have their title and year below them. */
internal val LocalPosterTitles = staticCompositionLocalOf { true }

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun RichPosterCard(
    item: CatalogItem,
    caption: String,
    watch: PosterWatch?,
    metadataCache: WatchMetadataCache,
    onClick: () -> Unit,
    onActions: () -> Unit,
    modifier: Modifier = Modifier,
    showLabels: Boolean = LocalPosterTitles.current,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val cardScale by animateFloatAsState(if (pressed) .97f else 1f, label = "media-card-press")
    PreloadOnPress(item, interaction)
    val haptics = LocalHapticFeedback.current
    val progress = watch?.progress
    val displayTitle = watch?.title ?: item.name
    // A series needs its episode list before its mark can say complete.
    LaunchedEffect(item.type, item.id, watch != null) {
        if (watch != null) metadataCache.load(item)
    }
    Column(
        modifier.scale(cardScale).combinedClickable(
            interactionSource = interaction,
            indication = null,
            onClickLabel = "Open $displayTitle",
            onLongClickLabel = "More actions for $displayTitle",
            onClick = onClick,
            onLongClick = {
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                onActions()
            },
        ),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Box(
            Modifier.fillMaxWidth().aspectRatio(2f / 3f).tvArtworkFocus(interaction, RoundedCornerShape(8.dp)).clip(RoundedCornerShape(8.dp))
                .background(MaterialTheme.colorScheme.surfaceContainer)
                .border(1.dp, ArtworkEdge, RoundedCornerShape(8.dp)),
        ) {
            AsyncImage(
                model = item.poster,
                contentDescription = displayTitle,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
            // Captions sit below the poster, so only darken the bottom edge when a progress rail sits on it.
            if (progress != null) Box(
                Modifier.fillMaxWidth().height(24.dp).align(Alignment.BottomCenter)
                    .background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = .5f)))),
            )
            PosterWatchStatus(watch?.state ?: PosterWatchState.Unwatched, Modifier.align(Alignment.TopStart).padding(6.dp), hasRail = progress.showsRail())
            // A library title has no rating of its own, so it shows the one its details brought, if they are here.
            PosterRating(ratingLabel(item.imdbRating) ?: ratingLabel(metadataCache.metadataFor(item)?.imdbRating), Modifier.align(Alignment.TopEnd).padding(6.dp))
            ProgressRail(progress, Modifier.align(Alignment.BottomCenter))
        }
        if (showLabels) {
            Column(verticalArrangement = Arrangement.spacedBy(1.dp)) {
                // One line, like Infuse, so every caption in a row shares a baseline; cut at a whole word.
                TidyEllipsisText(
                    displayTitle,
                    maxLines = 1,
                    style = MaterialTheme.typography.bodyMedium.copy(fontSize = 13.sp, lineHeight = 17.sp, fontWeight = FontWeight.Medium),
                    color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    shelfCaption(caption).replaceFirstChar(Char::uppercase),
                    maxLines = 1,
                    color = TertiaryText,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
}

/**
 * A Watch history row. Shows the watched episode's own image, or the saved cover until metadata arrives.
 * Each card loads its own title while it is on screen, so a long history never requests every show.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun RichProgressCard(
    progress: ProgressSummary,
    metadataCache: WatchMetadataCache,
    offline: Boolean,
    onClick: () -> Unit,
    onActions: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val displayTitle = progressDisplayTitle(progress)
    val item = CatalogItem(progress.mediaId, progress.mediaType, progress.name)
    LaunchedEffect(item.type, item.id, metadataCache, offline) {
        if (!offline) metadataCache.load(item, includeMovies = true)
    }
    val metadata = metadataCache.metadataFor(item)
    val video = remember(progress, metadata) { watchedEpisode(progress, metadata?.videos.orEmpty()) }
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val cardScale by animateFloatAsState(if (pressed) .98f else 1f, label = "progress-card-press")
    val haptics = LocalHapticFeedback.current
    Column(
        modifier.scale(cardScale).combinedClickable(
            interactionSource = interaction,
            indication = null,
            onClickLabel = "Resume $displayTitle",
            onLongClickLabel = "More actions for $displayTitle",
            onClick = onClick,
            onLongClick = {
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                onActions()
            },
        ),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).tvArtworkFocus(interaction, RoundedCornerShape(12.dp)).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surfaceVariant)) {
            Box(Modifier.fillMaxSize().background(Brush.linearGradient(listOf(Color(0xFF342B55), Color(0xFF17151E)))))
            WideArtwork(displayTitle, video?.thumbnail, metadata, progress.poster)
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = .45f)))))
            ProgressRail(progress, Modifier.align(Alignment.BottomCenter))
        }
        Text(displayTitle, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.Medium)
        Text(
            progress.videoTitle ?: listOfNotNull(progress.season?.let { "S$it" }, progress.episode?.let { "E$it" })
                .joinToString(" · ").ifBlank { "${progress.positionMs / 60_000} min watched" },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** Marks the picture a remote is on. Captions stay outside, so the ring never crosses text. */
private fun Modifier.tvArtworkFocus(interaction: MutableInteractionSource, shape: Shape): Modifier = composed {
    if (LocalTvPresentation.current == null) return@composed this
    val focused by interaction.collectIsFocusedAsState()
    if (focused) border(3.dp, Color.White, shape) else this
}

@Composable
private fun PosterWatchStatus(state: PosterWatchState, modifier: Modifier = Modifier, hasRail: Boolean = false) {
    if (state == PosterWatchState.Unwatched) return
    val complete = state == PosterWatchState.Complete
    val tv = LocalTvPresentation.current != null
    // From a couch the minus reads as "remove", and the progress rail already says "started".
    if (tv && !complete && hasRail) return
    val icon = if (complete) Icons.Rounded.Check else if (tv) Icons.Rounded.PlayArrow else Icons.Rounded.Remove
    Surface(
        modifier = modifier.size(24.dp),
        shape = CircleShape,
        color = if (complete) Color(0xFF39D98A) else MaterialTheme.colorScheme.primary,
        contentColor = if (complete) Color(0xFF002C18) else MaterialTheme.colorScheme.onPrimary,
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(icon, if (complete) "Complete" else "Partially watched", Modifier.size(15.dp))
        }
    }
}

private fun ProgressSummary?.showsRail(): Boolean = this != null && !watched && durationMs > 0 && positionMs > 0

@Composable
private fun ProgressRail(progress: ProgressSummary?, modifier: Modifier = Modifier) {
    if (progress == null || !progress.showsRail()) return
    LinearProgressIndicator(
        progress = { (progress.positionMs.toFloat() / progress.durationMs).coerceIn(0f, 1f) },
        modifier = modifier.fillMaxWidth().height(4.dp),
        color = MaterialTheme.colorScheme.primary,
        trackColor = Color.White.copy(alpha = .22f),
    )
}

/** The title menu's container: a bottom sheet for touch, a centered dialog for a remote. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ActionSheetFrame(onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    if (LocalTvPresentation.current == null) {
        ModalBottomSheet(
            onDismissRequest = onDismiss,
            sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            containerColor = Color(0xFF171719),
        ) {
            Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(bottom = 8.dp), content = content)
        }
        return
    }
    val firstAction = remember { FocusRequester() }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        LaunchedEffect(Unit) { firstAction.requestFocusWhenReady() }
        Column(
            Modifier
                .width(380.dp)
                .heightIn(max = 480.dp)
                .background(Color(0xFF18181B), RoundedCornerShape(16.dp))
                .border(1.dp, Color.White.copy(alpha = .10f), RoundedCornerShape(16.dp))
                .padding(10.dp)
                .verticalScroll(rememberScrollState())
                .focusRequester(firstAction)
                .focusGroup(),
            content = content,
        )
    }
}

@Composable
internal fun MediaActionSheet(
    target: MediaActionTarget?,
    snapshot: ProfileSnapshot?,
    metadataCache: WatchMetadataCache? = null,
    onDismiss: () -> Unit,
    onPlay: (MediaActionTarget) -> Unit,
    onDetails: (MediaActionTarget) -> Unit,
    onMutation: suspend (ProfileMutation) -> Result<Unit>,
) {
    // Keep mutation work owned by the screen-level sheet call, even after the
    // active sheet is dismissed and its target is cleared.
    val scope = rememberCoroutineScope()
    val active = target ?: return
    var removingHistory by remember(active.progress?.videoId) { mutableStateOf(false) }
    val saved = snapshot?.library.orEmpty().any { it.type == active.item.type && it.id == active.item.id }
    val progress = active.progress
    val queue = snapshot?.queue.orEmpty()
    val seriesVideos = active.videos.ifEmpty { metadataCache?.videosFor(active.item).orEmpty() }
    val resolvedVideo = active.video ?: progress?.let { savedProgress ->
        seriesVideos.firstOrNull { progressMatchesVideo(savedProgress, it) }
    }
    val queueItem = playbackQueueItem(active.item, resolvedVideo)
    val queueIndex = queueItem?.let { item -> queue.indexOfFirst { it.key == item.key } } ?: -1
    val watchProgress = progress?.takeIf { resolvedVideo == null || progressMatchesVideo(it, resolvedVideo) }
    val titleHistory = snapshot?.progressIndex?.forTitle(active.item.type, active.item.id).orEmpty()
    val releasedVideos = seriesWatchVideos(seriesVideos)
    val releasedIds = releasedVideos.mapTo(mutableSetOf(), VideoItem::id)
    val today = Clock.System.now().toString().take(10)
    val canQueueActiveVideo = queueItem != null && (
        active.item.type != "series" ||
            resolvedVideo != null && seriesVideos.any { it.id == resolvedVideo.id } && canQueueEpisode(resolvedVideo, today)
        )
    val seriesProgress = titleHistory.filter { it.videoId in releasedIds }
    val seriesComplete = releasedVideos.isNotEmpty() && releasedVideos.all { video ->
        seriesProgress.any { it.videoId == video.id && it.watched }
    }
    val seasonVideos = active.season?.let { seasonWatchVideos(seriesVideos, it) }.orEmpty()
    val seasonIds = seasonVideos.mapTo(mutableSetOf(), VideoItem::id)
    val seasonProgress = titleHistory.filter { it.videoId in seasonIds }
    val seasonComplete = seasonVideos.isNotEmpty() && seasonVideos.all { video ->
        seasonProgress.any { it.videoId == video.id && it.watched }
    }
    val episodeSeasonVideos = if (active.context == MediaActionContext.Episode && active.video != null) {
        seasonWatchVideos(seriesVideos, active.video.season ?: 1)
    } else {
        emptyList()
    }
    val episodeSeasonIds = episodeSeasonVideos.mapTo(mutableSetOf(), VideoItem::id)
    val episodeSeasonProgress = titleHistory.filter { it.videoId in episodeSeasonIds }
    val episodeSeasonComplete = episodeSeasonVideos.isNotEmpty() && episodeSeasonVideos.all { video ->
        episodeSeasonProgress.any { it.videoId == video.id && it.watched }
    }
    LaunchedEffect(active.item.type, active.item.id, active.context, metadataCache) {
        if (active.item.type == "series" && active.video == null) {
            metadataCache?.load(active.item)
        }
    }
    ActionSheetFrame(onDismiss) {
        Text(
            resolvedVideo?.title
                ?: resolvedVideo?.name
                ?: active.season?.let { if (it == 0) "Specials" else "Season $it" }
                ?: progress?.videoTitle
                ?: active.item.name,
            modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
            style = MaterialTheme.typography.titleMedium,
            fontWeight = FontWeight.Bold,
            color = Color.White,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        if (active.context != MediaActionContext.Browse && active.context != MediaActionContext.Season && active.canPlay) {
            ActionRow(if (watchProgress != null && watchProgress.positionMs > 0 && !watchProgress.watched) "Resume" else "Play", Icons.Rounded.PlayArrow) {
                onDismiss(); onPlay(active)
            }
        }
        if (active.context != MediaActionContext.Episode && active.context != MediaActionContext.Season) {
            ActionRow("Details", Icons.Rounded.Info) { onDismiss(); onDetails(active) }
        }
        if (queueItem != null && (queueIndex >= 0 || canQueueActiveVideo)) {
            // Toasts fire before the mutation launches: dismissing this
            // sheet cancels its composition scope mid-network, and an emit
            // placed after the await would never run.
            fun addToQueueWithFeedback() {
                val next = queue.addToQueue(queueItem)
                val rank = next.indexOfFirst { it.key == queueItem.key } + 1
                QueueToasts.emit(if (rank <= 1) "Up next" else "Added to queue · #$rank")
                scope.launch { onMutation(ProfileMutation.SetQueue(next)) }
            }
            fun moveToFrontWithFeedback() {
                QueueToasts.emit("Playing next")
                scope.launch { onMutation(ProfileMutation.SetQueue(queue.moveToQueueFront(queueItem))) }
            }
            fun removeFromQueueWithFeedback() {
                QueueToasts.emit("Removed from queue")
                scope.launch { onMutation(ProfileMutation.SetQueue(queue.removeFromQueue(queueItem.key))) }
            }
            when {
                queueIndex == 0 -> ActionRow("Remove from queue", Icons.Rounded.PlaylistRemove) {
                    onDismiss()
                    removeFromQueueWithFeedback()
                }
                queueIndex > 0 -> {
                    if (canQueueActiveVideo) {
                        ActionRow("Move to next", Icons.Rounded.VerticalAlignTop) {
                            onDismiss()
                            moveToFrontWithFeedback()
                        }
                    }
                    ActionRow("Remove from queue", Icons.Rounded.PlaylistRemove) {
                        onDismiss()
                        removeFromQueueWithFeedback()
                    }
                }
                queue.isNotEmpty() && canQueueActiveVideo -> {
                    ActionRow("Play next", Icons.Rounded.SkipNext) {
                        onDismiss()
                        moveToFrontWithFeedback()
                    }
                    ActionRow("Add to queue", Icons.Rounded.PlaylistAdd) {
                        onDismiss()
                        addToQueueWithFeedback()
                    }
                }
                canQueueActiveVideo -> ActionRow("Add to queue", Icons.Rounded.PlaylistAdd) {
                    onDismiss()
                    addToQueueWithFeedback()
                }
            }
        }
        if (active.context == MediaActionContext.Season) {
            ActionRow(
                if (seasonVideos.isEmpty()) "No released episodes available"
                else if (seasonComplete) "Mark season unwatched"
                else "Mark season watched",
                if (seasonComplete) Icons.Rounded.Replay else Icons.Rounded.Check,
                enabled = seasonVideos.isNotEmpty(),
            ) {
                onDismiss()
                scope.launch {
                    onMutation(
                        ProfileMutation.SetSeriesWatched(
                            active.item,
                            seasonVideos,
                            seasonProgress,
                            !seasonComplete,
                        ),
                    )
                }
            }
        } else if (
            (active.context == MediaActionContext.Browse || active.context == MediaActionContext.Library) &&
            active.item.type == "series" && active.video == null
        ) {
            ActionRow(
                if (releasedVideos.isEmpty()) "Loading series episodes…"
                else if (seriesComplete) "Mark series unwatched"
                else "Mark series watched",
                if (seriesComplete) Icons.Rounded.Replay else Icons.Rounded.Check,
                enabled = releasedVideos.isNotEmpty(),
            ) {
                onDismiss()
                scope.launch {
                    onMutation(
                        ProfileMutation.SetSeriesWatched(
                            active.item,
                            releasedVideos,
                            seriesProgress,
                            !seriesComplete,
                        ),
                    )
                }
            }
        } else if (
            watchProgress != null || active.item.type == "movie" || active.context == MediaActionContext.Episode ||
            (active.video != null && active.canPlay)
        ) {
            ActionRow(
                if (watchProgress?.watched == true) "Mark unwatched" else "Mark watched",
                if (watchProgress?.watched == true) Icons.Rounded.Replay else Icons.Rounded.Check,
            ) {
                onDismiss()
                scope.launch { onMutation(ProfileMutation.SetWatched(active.item, watchProgress, active.video, watchProgress?.watched != true)) }
            }
        }
        if (active.context == MediaActionContext.Episode && episodeSeasonVideos.isNotEmpty()) {
            ActionRow(
                if (episodeSeasonComplete) "Mark season unwatched" else "Mark season watched",
                if (episodeSeasonComplete) Icons.Rounded.Replay else Icons.Rounded.Check,
            ) {
                onDismiss()
                scope.launch {
                    onMutation(
                        ProfileMutation.SetSeriesWatched(
                            active.item,
                            episodeSeasonVideos,
                            episodeSeasonProgress,
                            !episodeSeasonComplete,
                        ),
                    )
                }
            }
        }
        if (active.context == MediaActionContext.Continue && progress != null) {
            ActionRow("Remove from Continue Watching", Icons.Rounded.VisibilityOff) {
                onDismiss(); scope.launch { onMutation(ProfileMutation.SetDismissed(progress, true)) }
            }
        }
        if (active.context != MediaActionContext.Episode && active.context != MediaActionContext.Continue) {
            ActionRow(if (saved) "Remove from library" else "Add to library", if (saved) Icons.Rounded.BookmarkRemove else Icons.Rounded.BookmarkAdd, destructive = saved) {
                onDismiss(); scope.launch { onMutation(ProfileMutation.SetLibrary(active.item, !saved)) }
            }
        }
        val addToCollection = LocalAddToCollection.current
        if (addToCollection != null && (active.context == MediaActionContext.Browse || active.context == MediaActionContext.Library)) {
            ActionRow("Add to collection…", Icons.Rounded.LibraryAdd) { onDismiss(); addToCollection(active.item) }
        }
        if (active.context == MediaActionContext.History && progress != null) {
            ActionRow("Remove from history", Icons.Rounded.DeleteOutline, destructive = true) { removingHistory = true }
        }
    }
    if (removingHistory && progress != null) {
        AlertDialog(
            onDismissRequest = { removingHistory = false },
            title = { Text("Remove from history?") },
            text = { Text("This removes ${active.item.name} from this profile’s watch history.") },
            dismissButton = { TextButton(onClick = { removingHistory = false }) { Text("Cancel") } },
            confirmButton = {
                TextButton(onClick = {
                    removingHistory = false
                    onDismiss()
                    scope.launch { onMutation(ProfileMutation.RemoveProgress(progress)) }
                }) { Text("Remove", color = MaterialTheme.colorScheme.error) }
            },
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ActionRow(label: String, icon: androidx.compose.ui.graphics.vector.ImageVector, destructive: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    ListItem(
        headlineContent = { Text(label, color = if (!enabled) MaterialTheme.colorScheme.onSurfaceVariant else if (destructive) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface) },
        leadingContent = { Icon(icon, null, tint = if (!enabled) MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = .5f) else if (destructive) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.fillMaxWidth().focusRing(RoundedCornerShape(12.dp)).clip(RoundedCornerShape(12.dp)).combinedClickable(enabled = enabled, onClick = onClick),
    )
}

/** A running series' "2022–" reads as unfinished on a one-line caption; shelves show just the start year. */
internal fun shelfCaption(caption: String): String = caption.trimEnd().removeSuffix("–").removeSuffix("-").trimEnd()

/** On a details meta line a running series reads "2025–present"; finished ranges and single years pass through. */
internal fun detailYears(releaseInfo: String): String =
    releaseInfo.trimEnd().let { if (it.endsWith("–") || it.endsWith("-")) "${it.dropLast(1).trimEnd()}–present" else it }
