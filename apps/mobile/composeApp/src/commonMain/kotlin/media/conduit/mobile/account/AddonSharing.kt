package media.conduit.mobile.account

import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Stands in for a missing `addonSourceProfileId`: the server can only link to the primary profile. */
internal const val UNSUPPORTED_ADDON_SOURCE = ""

enum class AddonAction { Link, Merge, Replace }

/** Where a profile gets its add-ons from. A null choice means it keeps its own. */
data class AddonChoice(val action: AddonAction, val sourceId: String)

/** The profiles that can share add-ons with [profile], primary first. A new profile joins the first household. */
internal fun BootstrapResponse.addonProfiles(profile: ProfileSummary?): List<ProfileSummary> =
    (households.firstOrNull { household -> household.profiles.any { it.id == profile?.id } } ?: households.firstOrNull())
        ?.profiles.orEmpty()

private fun List<ProfileSummary>.supportAddonSharing() = any { it.addonSourceProfileId != UNSUPPORTED_ADDON_SOURCE }

/** The profile whose add-ons this one uses, or null when it has its own. */
internal fun addonSource(profile: ProfileSummary, profiles: List<ProfileSummary>): ProfileSummary? {
    val sourceId = if (profiles.supportAddonSharing()) profile.addonSourceProfileId
    else profiles.firstOrNull()?.id.takeIf { profile.usesPrimaryAddons }
    return profiles.firstOrNull { it.id == sourceId && it.id != profile.id }
}

/**
 * What can be done with a source's add-ons. A null [target] is a profile being created, which has
 * nothing to replace. Empty when the source already uses the target's add-ons.
 */
internal fun addonActions(target: ProfileSummary?, source: ProfileSummary, profiles: List<ProfileSummary>): List<AddonAction> {
    if (target != null && usesAddonsOf(source, target, profiles)) return emptyList()
    if (profiles.supportAddonSharing()) {
        return if (target == null) listOf(AddonAction.Link, AddonAction.Merge) else AddonAction.entries
    }
    val isPrimary = source.id == profiles.firstOrNull()?.id
    return listOfNotNull(AddonAction.Link.takeIf { isPrimary }, AddonAction.Merge.takeIf { target == null })
}

private fun usesAddonsOf(profile: ProfileSummary, target: ProfileSummary, profiles: List<ProfileSummary>): Boolean {
    val visited = mutableSetOf<String>()
    var current: ProfileSummary? = profile
    while (current != null && visited.add(current.id)) {
        if (current.id == target.id) return true
        current = addonSource(current, profiles)
    }
    return false
}

/** Fields for creating a profile. Without any, it starts with the default add-ons. */
internal fun newProfileAddonFields(choice: AddonChoice?, profiles: List<ProfileSummary>): JsonObject = when (choice?.action) {
    null -> JsonObject(emptyMap())
    AddonAction.Link -> addonLinkFields(choice.sourceId, profiles)
    else -> buildJsonObject { put("copyAddonsFromProfileId", choice.sourceId) }
}

/** Servers that know `addonSourceProfileId` ignore the older flag next to it. */
internal fun addonLinkFields(sourceId: String?, profiles: List<ProfileSummary>): JsonObject = buildJsonObject {
    if (sourceId == null) put("addonSourceProfileId", JsonNull) else put("addonSourceProfileId", sourceId)
    put("usesPrimaryAddons", sourceId != null && sourceId == profiles.firstOrNull()?.id)
}

internal fun describeAddonSource(target: ProfileSummary?, choice: AddonChoice?, profiles: List<ProfileSummary>): String {
    if (target != null) return addonSource(target, profiles)?.let { "Uses ${it.name}'s add-ons" } ?: "Uses its own add-ons"
    val source = profiles.firstOrNull { it.id == choice?.sourceId } ?: return "Starts with the default add-ons"
    return if (choice?.action == AddonAction.Link) "Links to ${source.name}'s add-ons" else "Starts with a copy of ${source.name}'s add-ons"
}

/** The wording for one source. Counts are null until known. */
internal class AddonActionText(
    target: ProfileSummary?,
    private val source: ProfileSummary,
    linked: Boolean,
    targetCount: Int?,
    private val sourceCount: Int?,
) {
    private val name = target?.name ?: "the new profile"
    private val isNew = target == null
    private val linked = linked && !isNew

    // A linked profile lists its source's add-ons, so its own are not known here.
    private val doomed = when {
        this.linked -> "the add-ons $name had before linking"
        targetCount != null && targetCount > 0 -> "the ${addonCount(targetCount)} $name has now"
        else -> "the add-ons $name has now"
    }

    fun title(action: AddonAction) = when (action) {
        AddonAction.Link -> "Link to ${source.name}"
        AddonAction.Merge -> if (isNew) "Copy from ${source.name}" else "Copy, keep $name's add-ons"
        AddonAction.Replace -> "Copy, replace $name's add-ons"
    }

    fun detail(action: AddonAction) = when (action) {
        AddonAction.Link -> "Always the same as ${source.name}'s. Changes there show up here."
        AddonAction.Merge -> when {
            isNew -> "Starts with the same add-ons. Each profile changes on its own after that."
            linked -> "Stops linking, then adds the ones $name is missing."
            else -> "Adds the ones $name is missing. Nothing is removed."
        }
        AddonAction.Replace -> "Deletes $doomed, then copies ${source.name}'s${sourceCount?.takeIf { it > 0 }?.let { " $it" }.orEmpty()}."
    }

    val confirmTitle = "Replace $name's add-ons?"
    val confirmMessage: String
        get() {
            val copied = sourceCount?.takeIf { it > 0 }?.let(::addonCount) ?: "add-ons"
            return "This deletes $doomed and copies $copied from ${source.name}. You can't undo this."
        }
}

private fun addonCount(count: Int) = if (count == 1) "1 add-on" else "$count add-ons"
