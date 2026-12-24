package media.conduit.mobile.account

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import media.conduit.mobile.foundation.SecureStore
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

const val PIN_LENGTH = 4
const val KIDS_DESCRIPTION = "Marks a child's profile."
const val NO_PASSWORD_HINT = "If your account has no password, sign out, sign in again, and leave this empty."

/** Shows that a change is allowed. */
sealed interface PinProof {
    data object None : PinProof
    data class Pin(val pin: String) : PinProof
    /** The way back in after a forgotten PIN. */
    data class Password(val password: String) : PinProof
}

/** A salted hash of the last PIN that opened a profile, for opening it again without the server. */
@Serializable
private data class OfflinePin(val lock: String, val salt: String, val hash: String, val misses: Int = 0)

/**
 * Which profile is open on this device. A PIN is asked for after a cold start, after switching, and
 * after the PIN changed. The server checks PINs and limits guesses. Without a connection, only a PIN
 * that this device has seen the server accept opens the profile.
 */
class ProfileLocks(
    private val api: ConduitApi,
    private val secureStore: SecureStore,
    private val iterations: Int = 120_000,
) {
    private var open by mutableStateOf(emptySet<Pair<String, String?>>())

    fun isLocked(profile: ProfileSummary): Boolean = profile.lock != null && profile.id to profile.lock !in open

    fun markOpen(profile: ProfileSummary) {
        open = open + (profile.id to profile.lock)
    }

    /** Locks every profile but this one. */
    fun leaveAllBut(profileId: String) {
        open = open.filterTo(mutableSetOf()) { it.first == profileId }
    }

    /** Signing out forgets the PINs too. */
    fun clear(profiles: List<ProfileSummary>) {
        open = emptySet()
        profiles.forEach { secureStore.remove(key(it.id)) }
    }

    /** Opens the profile or throws what to tell the user. */
    suspend fun unlock(baseUrl: String, token: String, profile: ProfileSummary, proof: PinProof) {
        try {
            api.unlockProfile(baseUrl, token, profile.id, proof)
            if (proof is PinProof.Pin) remember(profile, proof.pin)
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
            // Any answer about the PIN counts. Everything else means the server can't be asked.
            if ((cause as? ServerRequestException)?.statusCode in 400..499) throw cause
            if (proof !is PinProof.Pin) throw ServerRequestException("Connect to your server to use the account password")
            unlockOffline(profile, proof.pin)
        }
        markOpen(profile)
    }

    /** Lets [pin], which the server accepted, open [profile] without a connection. */
    suspend fun remember(profile: ProfileSummary, pin: String) {
        @OptIn(ExperimentalUuidApi::class)
        val salt = Uuid.random().toString()
        store(profile.id, OfflinePin(profile.lock ?: return, salt, hash(pin, salt)))
    }

    private suspend fun unlockOffline(profile: ProfileSummary, pin: String) {
        val saved = secureStore.get(key(profile.id))
            ?.let { runCatching { Json.decodeFromString<OfflinePin>(it) }.getOrNull() }
            ?.takeIf { it.lock == profile.lock }
            ?: throw ServerRequestException("Connect to your server to open this profile")
        // Counted before the check, so closing the app during it does not give a guess back.
        store(profile.id, saved.copy(misses = saved.misses + 1))
        if (hash(pin, saved.salt) == saved.hash) {
            store(profile.id, saved.copy(misses = 0))
            return
        }
        if (saved.misses + 1 >= MAX_OFFLINE_MISSES) secureStore.remove(key(profile.id))
        throw ServerRequestException("That PIN is not right")
    }

    private suspend fun hash(pin: String, salt: String): String = withContext(Dispatchers.Default) {
        pbkdf2Sha256(pin, salt.encodeToByteArray(), iterations).toHexString()
    }

    private fun store(profileId: String, value: OfflinePin) =
        secureStore.put(key(profileId), Json.encodeToString(value))

    private fun key(profileId: String) = "profile.pin.v1.$profileId"

    companion object {
        /** After this many wrong PINs without a connection, only the server can open the profile. */
        const val MAX_OFFLINE_MISSES = 5
    }
}

val LocalProfileLocks = staticCompositionLocalOf<ProfileLocks?> { null }

/** A 32-byte PBKDF2-HMAC-SHA256 key. */
internal expect fun pbkdf2Sha256(password: String, salt: ByteArray, iterations: Int): ByteArray

/** Whose PIN is being changed, and what the server is going to ask for. */
internal class PinTarget(
    val title: String,
    val description: String,
    val path: String,
    /** Null for the parental PIN, which opens every profile. */
    val profileId: String?,
    val exists: Boolean,
    /** A PIN guards the change already. */
    val asksForPin: Boolean,
    /** Only the account password allows it. */
    val needsPassword: Boolean,
    val currentLabel: String,
)

/** Empty when the server has no PINs. [profile] is null while one is being added. */
internal fun pinTargets(bootstrap: BootstrapResponse, profile: ProfileSummary?): List<PinTarget> {
    val household = bootstrap.householdOf(profile)
    val hasParentalPin = household.hasParentalPin ?: return emptyList()
    val current = household.profiles.firstOrNull { it.id == profile?.id }
    return listOfNotNull(
        current?.let {
            PinTarget(
                title = "PIN for ${it.name}",
                description = "Asked for when this profile opens.",
                path = "/v1/profiles/${it.id}/pin",
                profileId = it.id,
                exists = it.hasPin,
                asksForPin = it.hasPin || hasParentalPin,
                needsPassword = false,
                currentLabel = if (it.hasPin) "Current PIN or parental PIN" else "Parental PIN",
            )
        },
        PinTarget(
            title = "Parental PIN",
            description = "Opens every profile, and locks those that are not for kids and have no age limit. Adding a profile or changing its limit takes it too.",
            path = "/v1/households/${household.id}/parental-pin",
            profileId = null,
            exists = hasParentalPin,
            asksForPin = hasParentalPin,
            needsPassword = !hasParentalPin && household.profiles.any { it.hasPin },
            currentLabel = "Current parental PIN",
        ),
    )
}

internal fun BootstrapResponse.householdOf(profile: ProfileSummary?): HouseholdSummary =
    households.firstOrNull { household -> household.profiles.any { it.id == profile?.id } } ?: households.first()

/** Whether saving takes the parental PIN: it guards adding a profile, which ones are for kids, and age limits. */
internal fun needsParentalPin(bootstrap: BootstrapResponse, profile: ProfileSummary?, kids: Boolean, limitChanged: Boolean = false): Boolean =
    (limitChanged || kids != profile?.isKids) && bootstrap.householdOf(profile).hasParentalPin == true

internal fun pinDigits(text: String): String = text.filter { it in '0'..'9' }.take(PIN_LENGTH)
