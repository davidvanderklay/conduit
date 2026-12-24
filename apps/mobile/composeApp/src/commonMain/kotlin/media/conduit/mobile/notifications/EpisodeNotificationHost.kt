package media.conduit.mobile.notifications

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.staticCompositionLocalOf
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import media.conduit.mobile.LocalTvPresentation
import media.conduit.mobile.SettingsAction
import media.conduit.mobile.SettingsGroup
import media.conduit.mobile.SettingsToggle
import media.conduit.mobile.account.AccountStatus
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.LibraryItemSummary
import media.conduit.mobile.account.ProfileSnapshot
import media.conduit.mobile.account.ProfileSummary
import media.conduit.mobile.foundation.DevicePreferences
import media.conduit.mobile.foundation.PlatformServices
import media.conduit.mobile.foundation.rememberAppLifecycleEvents
import media.conduit.mobile.rated
import media.conduit.mobile.rememberAllowed
import kotlin.time.Duration.Companion.seconds

/** Null on TV. */
internal val LocalEpisodeNotifications = staticCompositionLocalOf<EpisodeNotifications?> { null }

/** The notification that was tapped. The app opens it once the profile is, so a PIN still comes first. */
object EpisodeNotificationTaps {
    internal var pending by mutableStateOf<EpisodeNotificationTap?>(null)

    fun capture(tap: String?) {
        tap?.let { runCatching { Json.decodeFromString<EpisodeNotificationTap>(it) }.getOrNull() }?.let { pending = it }
    }
}

@Composable
internal expect fun rememberEpisodeNotifier(): EpisodeNotifier

/**
 * The notifications of the open profile. This sits above the PIN screen, because turning them off,
 * signing out, and switching to another profile have to remove the old ones even when it is locked.
 */
@Composable
internal fun rememberEpisodeNotifications(
    services: PlatformServices,
    account: AccountStatus,
    activeProfileId: String?,
    enabled: Boolean,
): EpisodeNotifications? {
    if (LocalTvPresentation.current != null) return null
    val notifier = rememberEpisodeNotifier()
    val notifications = remember(services, notifier) { EpisodeNotifications(services.settings, services.secure, notifier) }
    // While connecting, or without an answer from the server, the account may still be signed in.
    if (account == AccountStatus.Loading || account is AccountStatus.Error) return notifications
    val profiles = (account as? AccountStatus.SignedIn)?.bootstrap?.households.orEmpty().flatMap { it.profiles }
    val profile = (profiles.firstOrNull { it.id == activeProfileId } ?: profiles.firstOrNull()).takeIf { enabled }
    LaunchedEffect(notifications, notificationOwner(profile)) { notifications.keepOnlyFor(profile) }
    return notifications
}

/** Schedules what [snapshot] says is coming, and opens the notification that was tapped. */
@Composable
internal fun EpisodeNotificationEffects(
    enabled: Boolean,
    /** Whether the first screen is done loading. Scheduling waits, so that it does not slow that down. */
    ready: Boolean,
    profile: ProfileSummary?,
    snapshot: ProfileSnapshot?,
    api: ConduitApi,
    onOpen: (ProfileSnapshot, EpisodeNotificationTap) -> Unit,
) {
    val notifications = LocalEpisodeNotifications.current ?: return
    var settled by remember { mutableStateOf(false) }
    LaunchedEffect(ready) {
        if (!ready) return@LaunchedEffect
        delay(5.seconds)
        settled = true
    }
    // What an age limit hides is not announced either.
    val allowed = if (enabled && settled) rememberAllowed(snapshot?.library.orEmpty(), LibraryItemSummary::rated) else null
    val current by rememberUpdatedState(allowed?.takeUnless { it.checking }?.let { snapshot?.to(it.items) })
    // Dates can be old by the time the app is opened again.
    rememberAppLifecycleEvents(onForeground = notifications::refresh, onConnectivityRecovered = {})
    LaunchedEffect(notifications, notifications.refreshes, enabled && settled, profile?.id, notificationOwner(profile)) {
        if (!enabled || !settled || profile == null) return@LaunchedEffect
        snapshotFlow { current }.filterNotNull().collectLatest { (latest, library) ->
            if (latest.profileId != profile.id) return@collectLatest
            notifications.update(profile, library, latest.progressIndex) {
                api.loadMeta(latest.addons, it.type, it.id, refresh = true)
            }
        }
    }
    val tap = EpisodeNotificationTaps.pending
    LaunchedEffect(tap, snapshot != null) {
        if (tap == null || snapshot == null) return@LaunchedEffect
        EpisodeNotificationTaps.pending = null
        if (tap.profileId == snapshot.profileId) onOpen(snapshot, tap)
    }
}

/** Whether the system lets the app show notifications. */
internal interface NotificationAccess {
    /** Null until it is known. */
    val allowed: Boolean?
    suspend fun refresh()

    /** Shows the system's question, unless it was answered before. */
    suspend fun ask()
    fun openSystemSettings()
}

@Composable
internal expect fun rememberNotificationAccess(): NotificationAccess

@Composable
internal fun EpisodeNotificationSettings(preferences: DevicePreferences, update: (DevicePreferences) -> Unit) {
    val notifications = LocalEpisodeNotifications.current ?: return
    val access = rememberNotificationAccess()
    val scope = rememberCoroutineScope()
    rememberAppLifecycleEvents(onForeground = { scope.launch { access.refresh() } }, onConnectivityRecovered = {})
    LaunchedEffect(access) { access.refresh() }
    LaunchedEffect(access.allowed) { if (access.allowed == true) notifications.refresh() }
    SettingsGroup("Notifications") {
        SettingsToggle(
            "New episodes",
            "Tells you when a show in your library has a new episode",
            preferences.episodeNotifications,
        ) { on ->
            update(preferences.copy(episodeNotifications = on))
            if (on) scope.launch { access.ask() }
        }
        if (preferences.episodeNotifications && access.allowed == false) {
            SettingsAction("Notifications are blocked", "Allow them for conduit in system settings", onClick = access::openSystemSettings)
        }
    }
}
