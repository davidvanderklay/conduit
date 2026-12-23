package media.conduit.mobile.tv

import media.conduit.mobile.requestFocusWhenReady
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.VideoLibrary
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import kotlinx.coroutines.delay
import media.conduit.mobile.LocalPlatformBackEnabled
import media.conduit.mobile.PlatformBackHandler
import media.conduit.mobile.PlaybackPresentation
import media.conduit.mobile.TvShellModel
import media.conduit.mobile.account.ProfileSummary
import media.conduit.mobile.foundation.AppAction
import media.conduit.mobile.foundation.AppDestination
import media.conduit.mobile.foundation.ConduitMark
import media.conduit.mobile.profileColor
import media.conduit.mobile.fadeBetween
import media.conduit.mobile.rememberScreenFade

private enum class TvRailEntry(val label: String, val icon: ImageVector) {
    Home("Home", Icons.Rounded.Home),
    Search("Search", Icons.Rounded.Search),
    Discover("Discover", Icons.Rounded.Explore),
    Library("Library", Icons.Rounded.VideoLibrary),
    Settings("Settings", Icons.Rounded.Settings),
}

/** How long a second Back on Home's side menu leaves the app. */
private const val ExitConfirmMs = 3_000L

/** Screens without their own rail entry highlight the entry they were opened from. */
private fun AppDestination.railEntry(searching: Boolean): TvRailEntry = when (this) {
    AppDestination.Home, AppDestination.ContinueWatching -> TvRailEntry.Home
    AppDestination.Search -> if (searching) TvRailEntry.Search else TvRailEntry.Discover
    AppDestination.Library, AppDestination.Calendar -> TvRailEntry.Library
    AppDestination.Profile -> TvRailEntry.Settings
}

/**
 * The signed-in TV frame: a left rail, the active destination, and the details
 * page layered above. Only the top layer accepts D-pad focus, and each layer
 * gets its previous focus back when the one above it closes.
 */
@Composable
internal fun TvShell(model: TvShellModel) {
    val destination = model.state.destination
    val playerOpen = model.playbackSession.state.presentation != PlaybackPresentation.Closed
    val railFocus = remember { FocusRequester() }
    val railSelection = remember { FocusRequester() }
    val contentFocus = remember { FocusRequester() }
    var railFocused by remember { mutableStateOf(false) }
    var profilesOpen by remember { mutableStateOf(false) }
    // Search and Discover share a destination, because the app opens either one from a title's cast or genres.
    var searchChosen by remember { mutableStateOf(false) }
    LaunchedEffect(model.browseQuery) { if (model.browseQuery.isNotBlank()) searchChosen = true }
    LaunchedEffect(model.detailsOpen) { searchChosen = model.browseQuery.isNotBlank() }
    val searching = searchChosen || model.browseQuery.isNotBlank()
    val entry = destination.railEntry(searching)
    val page = destination to entry
    val memories = remember(model.activeProfile?.id) { mutableMapOf<Pair<AppDestination, TvRailEntry>, TvFocusMemory>() }
    val memory = memories.getOrPut(page) { TvFocusMemory() }
    var exitArmed by remember { mutableStateOf(false) }
    LaunchedEffect(exitArmed) {
        if (!exitArmed) return@LaunchedEffect
        delay(ExitConfirmMs)
        exitArmed = false
    }
    var queueOpen by remember { mutableStateOf(false) }
    val covered = model.detailsOpen || playerOpen || profilesOpen || queueOpen || model.overlayOpen

    // The page stays closed to focus until this effect hands focus back. Otherwise Android picks
    // a target itself when the layer above closes: the rail, or another card that scrolls the page.
    var awaitingFocus by remember { mutableStateOf(false) }
    var returnToRail by remember { mutableStateOf(false) }
    // Choosing a page in the rail moves on to that page. A request stays open until focus has had its chance to move.
    var pageRequest by remember { mutableIntStateOf(0) }
    var handledRequest by remember { mutableIntStateOf(0) }
    LaunchedEffect(covered, page, pageRequest) {
        if (covered) {
            if (!awaitingFocus) returnToRail = railFocused
            awaitingFocus = true
            return@LaunchedEffect
        }
        val toRail = if (awaitingFocus) returnToRail else railFocused && pageRequest == handledRequest
        awaitingFocus = false
        if (toRail) {
            if (!railFocused) railFocus.requestFocusWhenReady()
        } else if (!memory.restore()) {
            contentFocus.requestFocusWhenReady()
        }
        handledRequest = pageRequest
    }
    PlatformBackHandler(
        enabled = !covered && !(exitArmed && railFocused && destination == AppDestination.Home),
        onBack = {
            when {
                !railFocused -> railFocus.requestFocus()
                destination != AppDestination.Home -> model.dispatch(AppAction.Navigate(AppDestination.Home))
                else -> exitArmed = true
            }
        },
    )

    CompositionLocalProvider(
        LocalTvPlayerOpen provides playerOpen,
        LocalPlatformBackEnabled provides (model.playbackSession.state.presentation != PlaybackPresentation.FullScreen),
        LocalContentColor provides Color.White,
    ) {
        val background = MaterialTheme.colorScheme.background
        val pages = rememberScreenFade(page)
        val layers = rememberScreenFade(model.detailsOpen)
        Box(Modifier.fillMaxSize().background(background).drawBehind { with(layers) { if (last == true) drawGone() } }) {
            Box(with(layers) { Modifier.fillMaxSize().staying(false, background) }.tvFocusBlocked { covered || awaitingFocus }) {
                Box(Modifier.fillMaxSize().fadeBetween(pages).focusRequester(contentFocus).focusGroup()) {
                    when (destination) {
                        AppDestination.Home, AppDestination.ContinueWatching -> TvHome(model, memory, active = !covered, focused = !covered && !railFocused)
                        AppDestination.Search -> if (searching) TvSearch(model, memory) else TvDiscover(model, memory)
                        AppDestination.Library, AppDestination.Calendar -> TvLibrary(model, memory, active = !covered, onQueue = { queueOpen = true })
                        AppDestination.Profile -> TvSettings(model, memory, active = !covered)
                    }
                }
                if (railFocused) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = .6f)))
                TvRail(
                    selected = entry,
                    entries = TvRailEntry.entries,
                    profile = model.activeProfile,
                    expanded = railFocused,
                    onSelect = { chosen ->
                        pageRequest++
                        searchChosen = chosen == TvRailEntry.Search
                        if (chosen == TvRailEntry.Discover) model.onBrowseQueryChange("")
                        model.dispatch(
                            AppAction.Navigate(
                                when (chosen) {
                                    TvRailEntry.Home -> AppDestination.Home
                                    TvRailEntry.Search, TvRailEntry.Discover -> AppDestination.Search
                                    TvRailEntry.Library -> AppDestination.Library
                                    TvRailEntry.Settings -> AppDestination.Profile
                                },
                            ),
                        )
                    },
                    onProfiles = { profilesOpen = true },
                    selectedFocus = railSelection,
                    modifier = Modifier
                        .align(Alignment.CenterStart)
                        .onFocusChanged { railFocused = it.hasFocus }
                        // Right always leaves the rail for the page: its last focused item, or its first.
                        .onPreviewKeyEvent { event ->
                            if (event.key != Key.DirectionRight) return@onPreviewKeyEvent false
                            if (event.type == KeyEventType.KeyDown && !memory.restore()) contentFocus.requestFocus()
                            true
                        }
                        .focusRequester(railFocus)
                        // Entering the rail lands on the current page, not the nearest icon or the last one used:
                        // choosing an actor or a genre changes the page from outside the rail.
                        .focusProperties { onEnter = { railSelection.requestFocus() } }
                        .focusGroup(),
                )
            }
            if (model.detailsOpen) {
                Box(
                    with(layers) { Modifier.fillMaxSize().leaving(background) }
                        .tvFocusBlocked(playerOpen || model.overlayOpen)
                        .tvFocusTrap(enabled = !playerOpen && !model.overlayOpen),
                ) { model.details() }
            }
            if (profilesOpen) {
                TvProfilePicker(
                    profiles = model.profiles,
                    active = model.activeProfile,
                    onSelect = { profile ->
                        // Choosing a profile leads to its page, not back to the rail.
                        returnToRail = false
                        profilesOpen = false
                        model.dispatch(AppAction.SelectProfile(profile.id))
                    },
                    onDismiss = { profilesOpen = false },
                )
            }
            if (queueOpen) {
                TvQueueDrawer(
                    model = model,
                    onClose = { queueOpen = false },
                )
            }
            if (exitArmed && railFocused && !covered) {
                TvNotice("Press Back again to leave conduit", Modifier.align(Alignment.BottomCenter).padding(bottom = TvSpacing.Edge))
            }
            SnackbarHost(model.notices, Modifier.align(Alignment.BottomCenter).padding(bottom = TvSpacing.Edge)) { data ->
                TvNotice(data.visuals.message)
            }
        }
    }
}

@Composable
private fun TvRail(
    selected: TvRailEntry,
    entries: List<TvRailEntry>,
    profile: ProfileSummary?,
    expanded: Boolean,
    onSelect: (TvRailEntry) -> Unit,
    onProfiles: () -> Unit,
    selectedFocus: FocusRequester,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier
            .fillMaxHeight()
            .width(if (expanded) 224.dp else TvSpacing.Rail)
            .background(
                if (expanded) SolidColor(Color(0xFF111113)) else Brush.horizontalGradient(listOf(Color(0x9909090B), Color.Transparent)),
            )
            .padding(start = 14.dp, top = TvSpacing.Edge, end = 14.dp, bottom = TvSpacing.Edge),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        ConduitMark(Modifier.padding(start = 6.dp).size(36.dp))
        Spacer(Modifier.weight(1f))
        entries.forEach { entry ->
            TvRailItem(
                label = entry.label,
                selected = entry == selected,
                expanded = expanded,
                onClick = { onSelect(entry) },
                modifier = if (entry == selected) Modifier.focusRequester(selectedFocus) else Modifier,
            ) { tint -> Icon(entry.icon, null, tint = tint, modifier = Modifier.size(24.dp)) }
        }
        Spacer(Modifier.weight(1f))
        TvRailItem(
            label = profile?.name ?: "Profiles",
            selected = false,
            expanded = expanded,
            onClick = onProfiles,
        ) { TvAvatar(profile, 28.dp) }
    }
}

@Composable
private fun TvRailItem(
    label: String,
    selected: Boolean,
    expanded: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    icon: @Composable (tint: Color) -> Unit,
) {
    TvFocusable(
        onClick = onClick,
        modifier = if (expanded) modifier.fillMaxWidth() else modifier,
        shape = RoundedCornerShape(24.dp),
        container = { focused ->
            when {
                focused -> TvColors.ControlFocused
                selected -> TvColors.Amber.copy(alpha = .15f)
                else -> Color.Transparent
            }
        },
    ) {
        Row(
            Modifier.height(48.dp).padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val tint = if (selected) TvColors.AmberSoft else Color.White
            icon(tint)
            if (expanded) {
                Text(label, color = tint, fontWeight = FontWeight.SemiBold, maxLines = 1, style = MaterialTheme.typography.bodyLarge)
            }
        }
    }
}

@Composable
internal fun TvAvatar(profile: ProfileSummary?, size: Dp, modifier: Modifier = Modifier) {
    val color = profile?.avatarColor?.let(::profileColor) ?: MaterialTheme.colorScheme.primary
    Box(modifier.size(size).clip(CircleShape).background(color), contentAlignment = Alignment.Center) {
        if (!profile?.avatarUrl.isNullOrBlank()) {
            AsyncImage(profile?.avatarUrl, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        } else {
            Text(
                profile?.name?.take(1)?.uppercase() ?: "P",
                color = Color.White,
                fontWeight = FontWeight.Bold,
                style = if (size >= 56.dp) MaterialTheme.typography.headlineMedium else MaterialTheme.typography.labelLarge,
            )
        }
    }
}

@Composable
private fun TvProfilePicker(
    profiles: List<ProfileSummary>,
    active: ProfileSummary?,
    onSelect: (ProfileSummary) -> Unit,
    onDismiss: () -> Unit,
) {
    val first = remember { FocusRequester() }
    LaunchedEffect(Unit) { first.requestFocusWhenReady() }
    PlatformBackHandler(onBack = onDismiss)
    Column(
        Modifier.fillMaxSize().background(Color(0xF509090B)).tvFocusTrap(),
        verticalArrangement = Arrangement.spacedBy(28.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text("Who is watching?", color = Color.White, style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.SemiBold)
        Row(horizontalArrangement = Arrangement.spacedBy(20.dp)) {
            profiles.forEach { profile ->
                TvFocusable(
                    onClick = { onSelect(profile) },
                    shape = RoundedCornerShape(16.dp),
                    modifier = if (profile.id == (active ?: profiles.firstOrNull())?.id) Modifier.focusRequester(first) else Modifier,
                ) {
                    Column(
                        Modifier.padding(14.dp).width(96.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        TvAvatar(profile, 80.dp)
                        Text(profile.name, color = Color.White, fontWeight = FontWeight.SemiBold, maxLines = 1)
                        if (profile.isKids) Text("Kids", color = TvColors.Muted, style = MaterialTheme.typography.labelSmall)
                    }
                }
            }
        }
    }
}

/** The playback queue outside the player, opened from the library. */
@Composable
private fun TvQueueDrawer(model: TvShellModel, onClose: () -> Unit) {
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocusWhenReady() }
    PlatformBackHandler(onBack = onClose)
    Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = .6f))) {
        Column(
            Modifier
                .align(Alignment.CenterEnd)
                .fillMaxHeight()
                .width(400.dp)
                .background(Color(0xF509090B))
                .padding(horizontal = 16.dp, vertical = TvSpacing.Edge)
                .focusRequester(focus)
                .tvFocusTrap(),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            TvQueueList(
                items = model.sync.snapshot?.queue.orEmpty(),
                onPlay = { item ->
                    onClose()
                    model.onPlayQueued(item)
                },
                onChange = { items -> model.onMutation(media.conduit.mobile.account.ProfileMutation.SetQueue(items)) },
            )
        }
    }
}
