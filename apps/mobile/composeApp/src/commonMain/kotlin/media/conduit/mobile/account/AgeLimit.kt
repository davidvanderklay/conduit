package media.conduit.mobile.account

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import media.conduit.mobile.coreValue

/** Stands in for a missing `ratingLimit`: the server cannot limit profiles. */
internal const val UNSUPPORTED_RATING_LIMIT = -1

/** What a kids profile is limited to when nothing else is chosen. The server uses it too. */
internal const val KIDS_RATING_LIMIT = 10

internal val RATING_LIMITS = listOf(
    6 to "All ages (G, TV-G)",
    KIDS_RATING_LIMIT to "Older kids (PG, TV-PG)",
    14 to "Teens (PG-13, TV-14)",
)

/** Whether this server can limit profiles. An older one, or one without TMDB, shows everything. */
internal fun BootstrapResponse.canLimitRatings(): Boolean =
    tmdbEnabled && households.any { household -> household.profiles.any { it.ratingLimit != UNSUPPORTED_RATING_LIMIT } }

/** The limit after the kids switch is changed. */
internal fun limitForKids(kids: Boolean): Int? = KIDS_RATING_LIMIT.takeIf { kids }

/** What to send for a chosen limit, if it changed. A kids profile without its own limit follows the default. */
internal fun ratingLimitFields(bootstrap: BootstrapResponse, saved: ProfileSummary?, kids: Boolean, limit: Int?): JsonObject {
    if (!bootstrap.canLimitRatings() || saved != null && kids == saved.isKids && limit == saved.ratingLimit) {
        return JsonObject(emptyMap())
    }
    return buildJsonObject { put("ratingLimit", limit.takeUnless { kids && it == KIDS_RATING_LIMIT }) }
}

@Serializable
data class RatedTitle(val type: String, val id: String)

@Serializable
data class Certification(
    val type: String,
    val id: String,
    /** Null when the title has no rating. A title the server could not check is left out. */
    val rating: String? = null,
)

/** The titles a profile was allowed to see, so it is not empty at the next launch or while offline. */
@Serializable
data class SavedAgeLimit(val maxAge: Int, val allowed: List<String>)

private const val MAX_TITLES = 100
/** The server looks up only so many new titles at once, so the rest are asked for again. */
private const val TRIES = 6
private const val FAILURES = 2
private const val RETRY_DELAY_MS = 3_000L
private const val SAVED_TITLES = 2_000
private val ratedId = Regex("(tt|tmdb:)\\d{1,12}")

/** The age limit of the open profile. A title is not allowed until its rating is known. */
internal class AgeLimit(
    private val maxAge: Int,
    saved: SavedAgeLimit? = null,
    private val save: (SavedAgeLimit) -> Unit = {},
    /** Ratings kept with the profile's downloads, which count when the server can't be asked. */
    downloaded: List<Certification> = emptyList(),
    /** Gets every answer, so that downloads keep the latest rating. */
    private val onRated: (List<Certification>) -> Unit = {},
    private val lookUp: suspend (List<RatedTitle>) -> List<Certification>,
) {
    private val saved = saved?.takeIf { it.maxAge == maxAge }?.allowed.orEmpty().toSet()

    private var ratings = downloaded.byTitle()
    private val downloaded = allowed(downloaded)

    /** Whether each title the server has checked since the app started is allowed. */
    var answers by mutableStateOf<Map<String, Boolean>>(emptyMap())
        private set

    /** Goes up when the server can be reached again, to ask about what could not be checked. */
    var retries by mutableIntStateOf(0)

    fun allows(title: RatedTitle): Boolean = title.key.let { answers[it] ?: downloaded[it] ?: (it in saved) }

    /** Whether the title is known to be above the limit, so that there is nothing to wait for. */
    fun refuses(title: RatedTitle): Boolean = title.key.let { answers[it] ?: downloaded[it] } == false

    /** Null when the title has no rating, or was not checked yet. */
    fun rating(title: RatedTitle): String? = ratings[title.key]

    /** Asks about the titles that are not checked yet. Returns whether all of them are now. */
    suspend fun check(titles: List<RatedTitle>): Boolean {
        var failures = 0
        repeat(TRIES) { attempt ->
            val missing = missing(titles).ifEmpty { return true }
            if (attempt > 0) delay(RETRY_DELAY_MS)
            val answered = try {
                ask(missing)
            } catch (cause: CancellationException) {
                throw cause
            } catch (_: Exception) {
                false
            }
            if (!answered && ++failures == FAILURES) return false
        }
        return missing(titles).isEmpty()
    }

    /** Only titles with an IMDb or TMDB id can be looked up. The others have no known rating. */
    fun missing(titles: List<RatedTitle>): List<RatedTitle> = titles
        .map { it.copy(type = ratedType(it.type)) }
        .filter { ratedId.matches(it.id) && (it.type == "movie" || it.type == "series") && it.key !in answers }
        .distinct()

    /** Returns whether the server could check any of them. */
    private suspend fun ask(titles: List<RatedTitle>): Boolean {
        val certifications = coroutineScope { titles.chunked(MAX_TITLES).map { async { lookUp(it) } }.awaitAll().flatten() }
        if (certifications.isEmpty()) return false
        val checked = withContext(Dispatchers.Default) { allowed(certifications) }
        // Another check may have finished meanwhile.
        answers = answers + checked
        ratings = ratings + certifications.byTitle()
        onRated(certifications)
        val current = answers
        val keep = current.filterValues { it }.keys.reversed() + saved.filter { it !in current }
        withContext(Dispatchers.Default) { save(SavedAgeLimit(maxAge, keep.take(SAVED_TITLES))) }
        return true
    }

    private fun allowed(titles: List<Certification>): Map<String, Boolean> =
        if (titles.isEmpty()) emptyMap() else titles.map { it.title.key }.zip(allowedRatings(maxAge, titles.map { it.rating })).toMap()
}

private fun List<Certification>.byTitle() = associate { it.title.key to it.rating }

private val Certification.title get() = RatedTitle(type, id)
internal val RatedTitle.key get() = titleKey(ratedType(type), id)

private fun ratedType(type: String) = if (type == "tv") "series" else type

private fun allowedRatings(maxAge: Int, ratings: List<String?>): List<Boolean> = coreValue(buildJsonObject {
    put("type", "allowedRatings")
    put("maxAge", maxAge)
    putJsonArray("ratings") { ratings.forEach { add(it?.let(::JsonPrimitive) ?: JsonNull) } }
}).jsonArray.map { it.jsonPrimitive.boolean }
