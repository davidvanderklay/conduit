package media.conduit.mobile.account

import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlinx.coroutines.CancellationException
import kotlin.time.Clock
import media.conduit.mobile.foundation.SecureStore

data class ProfileSyncState(
    val snapshot: ProfileSnapshot? = null,
    val refreshing: Boolean = false,
    val offline: Boolean = false,
    val error: String? = null,
    val issue: SyncIssue? = null,
    val lastSyncedAt: String? = null,
)

enum class SyncIssue { Network, Authentication, Server }

internal fun syncIssue(cause: Throwable): SyncIssue {
    if (cause is CancellationException) throw cause
    return when ((cause as? ServerRequestException)?.statusCode) {
        null -> if (cause is ServerRequestException || cause is kotlinx.io.IOException || cause is io.ktor.client.plugins.HttpRequestTimeoutException) SyncIssue.Network else SyncIssue.Server
        401 -> SyncIssue.Authentication
        else -> SyncIssue.Server
    }
}

internal fun profileSyncFailureState(snapshot: ProfileSnapshot?, cause: Throwable, lastSyncedAt: String? = null): ProfileSyncState {
    val issue = syncIssue(cause)
    return ProfileSyncState(
        snapshot = snapshot,
        offline = issue == SyncIssue.Network,
        error = when (issue) {
            SyncIssue.Network -> "Unable to reach the server"
            SyncIssue.Authentication -> "Your session expired. Sign in again."
            SyncIssue.Server -> "Unable to synchronize this profile"
        },
        issue = issue,
        lastSyncedAt = lastSyncedAt,
    )
}

internal fun ProfileSnapshot.withProgressUpdate(update: ProgressSummary): ProfileSnapshot =
    withProgressUpdates(listOf(update))

internal fun ProfileSnapshot.withProgressUpdates(updates: Collection<ProgressSummary>): ProfileSnapshot {
    if (updates.isEmpty()) return this

    fun merge(items: List<ProgressSummary>): List<ProgressSummary> {
        val merged = linkedMapOf<String, ProgressSummary>()
        (items + updates).forEach { item ->
            val current = merged[item.videoId]
            if (current == null || item.updatedAt >= current.updatedAt) merged[item.videoId] = item
        }
        return merged.values.sortedWith(compareByDescending<ProgressSummary> { it.updatedAt }.thenByDescending { it.revision })
    }

    return copy(
        progress = merge(progress),
        history = merge(history),
        continueWatching = latestProgressByTitle(
            merge(continueWatching).filter { it.continueWatching && !it.dismissed },
        ),
    )
}

class ProfileSyncRepository(
    private val api: ConduitApi,
    private val secureStore: SecureStore,
    private val scope: String = "legacy",
) {
    private val json = Json { ignoreUnknownKeys = true }

    fun lastSyncedAt(profileId: String): String? = secureStore.get(timestampKey(profileId))

    fun cached(profileId: String): ProfileSnapshot? = secureStore.get(cacheKey(profileId))
        ?.let { runCatching { json.decodeFromString<ProfileSnapshot>(it) }.getOrNull() }
        ?.let { snapshot ->
            // Snapshots written before history had its own field stored history rows in progress.
            if (snapshot.history.isEmpty() && snapshot.progress.isNotEmpty()) snapshot.copy(history = snapshot.progress) else snapshot
        }

    /**
     * Refreshes a profile once its progress sync has run. A failed progress sync is reported on the
     * result but never holds back add-ons, library, or queue. Servers older than the incremental
     * progress API always fail that step.
     */
    suspend fun synchronize(
        baseUrl: String,
        token: String,
        profileId: String,
        progress: ProgressSyncResult,
        fallback: ProfileSnapshot? = null,
    ): ProfileSyncState {
        val failure = progress.failure
            ?: return synchronize(baseUrl, token, profileId, progressOverride = progress.items, fallback = fallback)
        logFailure("progress", failure)
        val current = (fallback ?: cached(profileId))?.withProgressUpdates(progress.items)
        if (syncIssue(failure) == SyncIssue.Authentication) {
            return profileSyncFailureState(current, failure, lastSyncedAt(profileId))
        }
        val result = synchronize(
            baseUrl, token, profileId,
            progressOverride = current?.progress ?: progress.items,
            fallback = fallback,
        )
        return if (result.issue != null) result else result.copy(
            issue = SyncIssue.Server,
            error = "Unable to synchronize watch progress",
        )
    }

    /** [fallback] is the snapshot already on screen. It outranks the stored cache, which may have failed to save. */
    suspend fun synchronize(
        baseUrl: String,
        token: String,
        profileId: String,
        preservedProgress: Collection<ProgressSummary> = emptyList(),
        progressOverride: List<ProgressSummary>? = null,
        fallback: ProfileSnapshot? = null,
    ): ProfileSyncState {
        val current = fallback ?: cached(profileId)
        return try {
            val unsentQueue = pushPendingQueue(baseUrl, token, profileId)
            val snapshot = api.synchronizeProfile(baseUrl, token, profileId, progressOverride)
                .withProgressUpdates(preservedProgress)
                .let { if (unsentQueue == null) it else it.copy(queue = unsentQueue) }
            val syncedAt = Clock.System.now().toString()
            save(snapshot, syncedAt)
            ProfileSyncState(snapshot = snapshot, lastSyncedAt = syncedAt)
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
            logFailure("profile", cause)
            val offlineSnapshot = current?.let { snapshot ->
                progressOverride?.let { progress ->
                    snapshot.copy(
                        progress = progress,
                        history = progress,
                        continueWatching = latestProgressByTitle(
                            progress.filter { it.continueWatching && !it.dismissed },
                        ),
                    )
                } ?: snapshot.withProgressUpdates(preservedProgress)
            }
            profileSyncFailureState(offlineSnapshot, cause, lastSyncedAt(profileId))
        }
    }

    /** Sends a queue saved while offline. Returns it if the server did not take it, so it stays on screen for the next try. */
    private suspend fun pushPendingQueue(baseUrl: String, token: String, profileId: String): List<PlaybackQueueItem>? {
        val pending = pendingQueue(profileId) ?: return null
        return try {
            api.replaceQueue(baseUrl, token, profileId, pending)
            clearPendingQueue(profileId)
            null
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
            logFailure("queue", cause)
            pending
        }
    }

    /**
     * Caches a snapshot for the next launch. Best effort: secure storage can reject a write,
     * and that must not cost the user the data they already have in memory.
     */
    fun save(snapshot: ProfileSnapshot, syncedAt: String? = null) {
        try {
            secureStore.put(cacheKey(snapshot.profileId), json.encodeToString(snapshot))
            syncedAt?.let { secureStore.put(timestampKey(snapshot.profileId), it) }
        } catch (cause: Exception) {
            logFailure("cache", cause)
        }
    }

    /** The Home rows of the last launch. They are stored securely because a poster address can hold a private key. */
    fun cachedHome(profileId: String): SavedHome? = secureStore.get(homeKey(profileId))
        ?.let { runCatching { json.decodeFromString<SavedHome>(it) }.getOrNull() }
        ?.takeIf { it.rows.isNotEmpty() }

    /** Keeps what the first screens of Home need until its rows have loaded. Best effort, like [save]. */
    fun saveHome(profileId: String, home: SavedHome) {
        try {
            val first = home.rows.filter { it.items.isNotEmpty() }.take(CachedHomeRows).map { it.copy(items = it.items.take(CachedHomeItems)) }
            secureStore.put(homeKey(profileId), json.encodeToString(home.copy(rows = first)))
        } catch (cause: Exception) {
            logFailure("home", cause)
        }
    }

    fun cachedAgeLimit(profileId: String): SavedAgeLimit? = secureStore.get(ageLimitKey(profileId))
        ?.let { runCatching { json.decodeFromString<SavedAgeLimit>(it) }.getOrNull() }

    /** Best effort, like [save]. */
    fun saveAgeLimit(profileId: String, limit: SavedAgeLimit) {
        try {
            secureStore.put(ageLimitKey(profileId), json.encodeToString(limit))
        } catch (cause: Exception) {
            logFailure("age-limit", cause)
        }
    }

    private fun logFailure(phase: String, cause: Throwable) {
        // Other messages can quote response bodies, which hold private add-on URLs.
        val detail = when (cause) {
            is ServerRequestException -> " status=${cause.statusCode}"
            is IllegalStateException -> " message=${cause.message}"
            else -> ""
        }
        LifecycleDiagnostics.event("profile.sync.failed", "phase=$phase type=${cause::class.simpleName ?: "unknown"}$detail")
    }

    fun savePendingQueue(profileId: String, items: List<PlaybackQueueItem>) {
        secureStore.put(pendingQueueKey(profileId), json.encodeToString(items))
    }

    fun pendingQueue(profileId: String): List<PlaybackQueueItem>? = secureStore.get(pendingQueueKey(profileId))
        ?.let { runCatching { json.decodeFromString<List<PlaybackQueueItem>>(it) }.getOrNull() }

    fun clearPendingQueue(profileId: String) = secureStore.remove(pendingQueueKey(profileId))

    fun clear(profileId: String) {
        secureStore.remove(cacheKey(profileId))
        secureStore.remove(timestampKey(profileId))
        secureStore.remove(homeKey(profileId))
        secureStore.remove(ageLimitKey(profileId))
        clearPendingQueue(profileId)
    }

    private fun ageLimitKey(profileId: String) = "profile.age-limit.v1.${scope.length}:$scope.$profileId"
    private fun homeKey(profileId: String) = "profile.home.v1.${scope.length}:$scope.$profileId"
    private fun cacheKey(profileId: String) = "profile.snapshot.v2.${scope.length}:$scope.$profileId"
    private fun timestampKey(profileId: String) = "profile.snapshot.time.v1.${scope.length}:$scope.$profileId"
    private fun pendingQueueKey(profileId: String) = "profile.queue.pending.v2.${scope.length}:$scope.$profileId"
}

/** The Home rows of the last launch, and the wide picture of each Continue Watching title. */
@Serializable
data class SavedHome(val rows: List<HomeCatalog>, val pictures: Map<String, String> = emptyMap())

private const val CachedHomeRows = 8
private const val CachedHomeItems = 15

internal fun profileCacheScope(baseUrl: String, accountId: String): String =
    "${baseUrl.length}:$baseUrl${accountId.length}:$accountId"
