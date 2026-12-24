package media.conduit.mobile.notifications

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import media.conduit.mobile.MobileCalendarRelease
import media.conduit.mobile.account.LibraryItemSummary
import media.conduit.mobile.account.MetaItem
import media.conduit.mobile.account.ProfileSummary
import media.conduit.mobile.account.ProgressIndex
import media.conduit.mobile.account.VideoItem
import media.conduit.mobile.account.titleKey
import media.conduit.mobile.buildMobileCalendarReleases
import media.conduit.mobile.foundation.SecureStore
import media.conduit.mobile.foundation.SettingsStore
import media.conduit.mobile.progressMatchesVideo
import kotlin.time.Clock
import kotlin.time.Duration.Companion.days
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Instant

@Serializable
data class EpisodeNotification(
    val id: String,
    /**
     * Clock time on the device, in milliseconds as if it were UTC. The time zone is applied when the
     * notification is due, so a trip abroad does not move it into the night.
     */
    val at: Long,
    val title: String,
    val text: String,
    val tap: EpisodeNotificationTap,
)

/** What a notification opens. Without a [mediaId] that is the calendar. */
@Serializable
data class EpisodeNotificationTap(
    val profileId: String,
    val mediaType: String? = null,
    val mediaId: String? = null,
    val videoId: String? = null,
)

/** Shows notifications later, without the app running. */
internal interface EpisodeNotifier {
    /**
     * Replaces everything scheduled before. [notifications] still has those of the past day, for a
     * notifier that is late with them.
     */
    fun schedule(notifications: List<EpisodeNotification>)

    /** Removes what is scheduled and what is on screen. */
    fun clear()
}

private val DAY = 1.days.inWholeMilliseconds
private val MORNING = 9.hours.inWholeMilliseconds
private val NIGHT = 22.hours.inWholeMilliseconds

/**
 * Clock time on the device when a release comes out. One with only a date counts from midnight in Los
 * Angeles, when streaming services publish. That is late enough to never be a day early in Asia or
 * Australia, and west of Los Angeles it waits for the date.
 */
private fun releaseTime(release: MobileCalendarRelease, utcOffset: (Long) -> Long): Long {
    val released = release.video?.released.orEmpty()
    val exact = if ("T" in released && "T00:00" !in released) runCatching { Instant.parse(released) }.getOrNull() else null
    if (exact != null) return clockTime(exact.toEpochMilliseconds(), utcOffset)
    val date = Instant.parse("${release.date}T00:00:00Z").toEpochMilliseconds()
    return maxOf(date, clockTime(date + 8.hours.inWholeMilliseconds, utcOffset))
}

/** The clock on the device at [instant], in milliseconds as if it were UTC. */
internal fun clockTime(
    instant: Long = Clock.System.now().toEpochMilliseconds(),
    utcOffset: (Long) -> Long = ::utcOffsetMillis,
): Long = instant + utcOffset(instant)

/** [clockTime], or the next morning if that is at night. */
internal fun notAtNight(clockTime: Long): Long {
    val midnight = clockTime.floorDiv(DAY) * DAY
    return when {
        clockTime < midnight + MORNING -> midnight + MORNING
        clockTime >= midnight + NIGHT -> midnight + DAY + MORNING
        else -> clockTime
    }
}

/**
 * One notification per show and day it has releases, once the last one is out. Soonest first. With
 * [hideTitles] there is one per day, and it names no show.
 */
internal fun planEpisodeNotifications(
    profileId: String,
    hideTitles: Boolean,
    shows: List<Pair<LibraryItemSummary, MetaItem>>,
    progress: ProgressIndex,
    now: Long,
    utcOffset: (Long) -> Long,
): List<EpisodeNotification> = buildMobileCalendarReleases(shows)
    .filter { release ->
        val video = release.video ?: return@filter false
        progress.forTitle(release.item.type, release.item.id).none { it.watched && progressMatchesVideo(it, video) }
    }
    .map { it to releaseTime(it, utcOffset) }
    .groupBy { (release, time) -> time.floorDiv(DAY) to if (hideTitles) "" else titleKey(release.item.type, release.item.id) }
    .map { (group, episodes) ->
        val releases = episodes.map { it.first }
        val show = releases.map { it.item }.distinctBy { titleKey(it.type, it.id) }.singleOrNull()
        EpisodeNotification(
            id = "${group.first}:${group.second}",
            at = notAtNight(episodes.maxOf { it.second }),
            title = when {
                hideTitles -> "New episodes"
                releases.size == 1 -> "New episode of ${releases.first().title}"
                else -> "${releases.size} new episodes of ${releases.first().title}"
            },
            text = if (hideTitles) "Open conduit to see them" else releases.joinToString("\n") { it.subtitle },
            tap = EpisodeNotificationTap(profileId, show?.type, show?.id, show?.let { releases.first().videoId }),
        )
    }
    .filter { it.at > clockTime(now, utcOffset) - DAY }
    .sortedBy { it.at }

/** The upcoming episodes of a library show, and when to ask the add-ons again. */
@Serializable
private data class CheckedShow(val nextCheck: Long, val upcoming: MetaItem)

private val CHECK_AGAIN = 12.hours.inWholeMilliseconds
private val RETRY = 15.minutes.inWholeMilliseconds
private const val PARALLEL_LOADS = 4

/**
 * Keeps the scheduled notifications in step with one profile's library. Release dates are saved, so
 * opening the app reschedules without asking the add-ons, and a failed request loses nothing.
 * Call it on the main thread.
 */
internal class EpisodeNotifications(
    private val settings: SettingsStore,
    private val secureStore: SecureStore,
    private val notifier: EpisodeNotifier,
    private val clock: Clock = Clock.System,
    private val utcOffset: (Long) -> Long = ::utcOffsetMillis,
) {
    private val json = Json { ignoreUnknownKeys = true }
    private var shows: Map<String, CheckedShow>? = null
    private var scheduled: List<EpisodeNotification>? = null

    /** Changes when [update] has to run again. */
    var refreshes by mutableIntStateOf(0)
        private set

    /** Schedules everything again. iOS takes nothing until the user allows notifications. */
    fun refresh() {
        scheduled = null
        refreshes++
    }

    /** Drops every notification that is not for [profile]. Null when nobody should get any. */
    fun keepOnlyFor(profile: ProfileSummary?) {
        val owner = notificationOwner(profile)
        if (settings.get(OWNER).orEmpty() == owner) return
        notifier.clear()
        secureStore.remove(SHOWS)
        shows = null
        scheduled = null
        settings.put(OWNER, owner)
    }

    suspend fun update(
        profile: ProfileSummary,
        library: List<LibraryItemSummary>,
        progress: ProgressIndex,
        loadMeta: suspend (LibraryItemSummary) -> MetaItem,
    ) {
        keepOnlyFor(profile)
        val series = library.filter { it.type != "movie" }
        reschedule(profile, series, progress)
        val due = series.filter { (saved()[it.key]?.nextCheck ?: 0) <= now() }
        if (due.isEmpty()) return
        try {
            due.chunked(PARALLEL_LOADS).forEach { chunk ->
                shows = saved() + coroutineScope { chunk.map { async { it.key to check(it, loadMeta) } }.awaitAll() }
            }
        } finally {
            save(profile, series)
        }
        reschedule(profile, series, progress)
    }

    private suspend fun check(item: LibraryItemSummary, loadMeta: suspend (LibraryItemSummary) -> MetaItem): CheckedShow = try {
        val meta = loadMeta(item)
        // An evening release is announced the next morning, and that can be late.
        val since = Instant.fromEpochMilliseconds(now() - 2 * DAY).toString().take(10)
        val upcoming = meta.videos.filter { it.released.orEmpty() >= since }
            .map { VideoItem(it.id, it.title, it.name, it.season, it.episode, it.released) }
        CheckedShow(now() + CHECK_AGAIN, MetaItem(item.id, item.type, meta.name, videos = upcoming))
    } catch (cause: CancellationException) {
        throw cause
    } catch (_: Exception) {
        CheckedShow(now() + RETRY, saved()[item.key]?.upcoming ?: MetaItem(item.id, item.type, item.name))
    }

    private suspend fun reschedule(profile: ProfileSummary, series: List<LibraryItemSummary>, progress: ProgressIndex) {
        val known = series.mapNotNull { item -> saved()[item.key]?.let { item to it.upcoming } }
        val plan = withContext(Dispatchers.Default) {
            planEpisodeNotifications(profile.id, profile.lock != null, known, progress, now(), utcOffset)
        }
        if (plan == scheduled || !owns(profile)) return
        notifier.schedule(plan)
        scheduled = plan
    }

    private fun now() = clock.now().toEpochMilliseconds()

    private val LibraryItemSummary.key get() = titleKey(type, id)

    private fun saved(): Map<String, CheckedShow> = shows
        ?: secureStore.get(SHOWS)?.let { runCatching { json.decodeFromString<Map<String, CheckedShow>>(it) }.getOrNull() }.orEmpty()
            .also { shows = it }

    /** Signing out can get ahead of an update. */
    private fun owns(profile: ProfileSummary) = settings.get(OWNER) == notificationOwner(profile)

    private fun save(profile: ProfileSummary, series: List<LibraryItemSummary>) {
        if (!owns(profile)) return
        val keys = series.mapTo(mutableSetOf()) { it.key }
        val kept = saved().filterKeys { it in keys }
        shows = kept
        // Best effort: without the saved copy, the next launch asks the add-ons again.
        runCatching { secureStore.put(SHOWS, json.encodeToString(kept)) }
    }

    private companion object {
        const val OWNER = "episode-notifications.owner.v1"
        const val SHOWS = "episode-notifications.shows.v1"
    }
}

/** Changes when what this profile may be told does, with a PIN or an age limit. That clears the old ones. */
internal fun notificationOwner(profile: ProfileSummary?): String =
    if (profile == null) "" else "${profile.id}:${profile.ratingLimit}:${if (profile.lock != null) "locked" else ""}"

internal expect fun utcOffsetMillis(epochMillis: Long): Long
