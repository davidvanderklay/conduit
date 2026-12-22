package media.conduit.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import media.conduit.mobile.account.AddonAction
import media.conduit.mobile.account.AddonActionText
import media.conduit.mobile.account.AddonChoice
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.ProfileSummary
import media.conduit.mobile.account.addonActions
import media.conduit.mobile.account.addonSource
import media.conduit.mobile.account.describeAddonSource

/**
 * The add-ons line of a profile. An existing [target] changes on the server before [onChosen] runs;
 * a new profile (null) only reports the [choice] to create it with.
 */
@Composable
internal fun AddonSourceRow(
    target: ProfileSummary?,
    profiles: List<ProfileSummary>,
    choice: AddonChoice?,
    api: ConduitApi,
    baseUrl: String,
    token: String,
    modifier: Modifier = Modifier,
    onChosen: (AddonChoice?) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    // Outlives the sheet, so a change that is still saving when it is dismissed is not missed.
    val scope = rememberCoroutineScope()
    val current = target?.let { addonSource(it, profiles) }?.let { AddonChoice(AddonAction.Link, it.id) } ?: choice
    val changeable = current != null || profiles.any { addonActions(target, it, profiles).isNotEmpty() }
    Row(
        Modifier.fillMaxWidth().clickable(enabled = changeable, role = Role.Button) { open = true }.then(modifier),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text("Add-ons", fontWeight = FontWeight.Medium)
            Text(describeAddonSource(target, choice, profiles), color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (changeable) Icon(Icons.Rounded.ChevronRight, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    if (open) AddonSourceSheet(target, profiles, current, api, baseUrl, token, scope, onDismiss = { open = false }) {
        open = false
        onChosen(it)
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun AddonSourceSheet(
    target: ProfileSummary?,
    profiles: List<ProfileSummary>,
    current: AddonChoice?,
    api: ConduitApi,
    baseUrl: String,
    token: String,
    scope: CoroutineScope,
    onDismiss: () -> Unit,
    onApplied: (AddonChoice?) -> Unit,
) {
    val sources = profiles.filter { it.id != target?.id }
    var sourceId by remember {
        mutableStateOf(current?.sourceId ?: sources.firstOrNull { addonActions(target, it, profiles).isNotEmpty() }?.id)
    }
    var picked by remember { mutableStateOf(current?.action ?: AddonAction.Link) }
    var confirming by remember { mutableStateOf(false) }
    var pending by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val source = sources.firstOrNull { it.id == sourceId }
    val actions = source?.let { addonActions(target, it, profiles) }.orEmpty()
    val action = picked.takeIf { it in actions } ?: actions.firstOrNull()
    val linked = target != null && current != null
    val sourceCount = addonCountState(source?.id, api, baseUrl, token)
    val targetCount = addonCountState(target?.id.takeIf { !linked }, api, baseUrl, token)
    val text = source?.let { AddonActionText(target, it, linked, targetCount, sourceCount) }

    fun apply(next: AddonChoice?) {
        if (target == null) return onApplied(next)
        scope.launch {
            pending = true
            error = null
            try {
                api.applyAddonChoice(baseUrl, token, target.id, next, profiles)
                onApplied(next)
            } catch (cause: CancellationException) {
                throw cause
            } catch (cause: Exception) {
                error = cause.message ?: "Unable to change add-ons"
            }
            pending = false
        }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = Color(0xFF171719),
    ) {
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).navigationBarsPadding().padding(start = 20.dp, end = 20.dp, bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("Add-ons for ${target?.name ?: "the new profile"}", style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
            Text("Use add-ons from", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                sources.forEach { profile ->
                    FilterChip(
                        selected = profile.id == sourceId,
                        onClick = { sourceId = profile.id },
                        enabled = !pending && addonActions(target, profile, profiles).isNotEmpty(),
                        label = { Text(profile.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        leadingIcon = { SourceAvatar(profile) },
                    )
                }
            }
            Column(Modifier.selectableGroup(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                actions.forEach { option ->
                    val selected = option == action
                    val shape = RoundedCornerShape(12.dp)
                    val accent = MaterialTheme.colorScheme.primary
                    Row(
                        Modifier.fillMaxWidth().clip(shape)
                            .background(if (selected) accent.copy(alpha = .06f) else Color.Transparent)
                            .border(1.dp, if (selected) accent.copy(alpha = .6f) else Color.White.copy(alpha = .1f), shape)
                            .selectable(selected, enabled = !pending, role = Role.RadioButton) { picked = option }
                            .padding(12.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        RadioButton(selected, null)
                        Column(Modifier.weight(1f)) {
                            Text(text?.title(option).orEmpty(), fontWeight = FontWeight.Medium)
                            Text(
                                text?.detail(option).orEmpty(),
                                color = if (option == AddonAction.Replace) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                }
            }
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            Button(
                onClick = {
                    if (source == null || action == null) return@Button
                    if (action == AddonAction.Replace) confirming = true else apply(AddonChoice(action, source.id))
                },
                enabled = !pending && action != null && AddonChoice(action, sourceId.orEmpty()) != current,
                modifier = Modifier.fillMaxWidth().height(52.dp),
            ) {
                Text(
                    when {
                        pending -> "Saving…"
                        action == AddonAction.Replace -> "Replace…"
                        action == AddonAction.Merge -> "Copy from ${source?.name}"
                        else -> "Link to ${source?.name.orEmpty()}"
                    },
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (current != null) TextButton(onClick = { apply(null) }, enabled = !pending, modifier = Modifier.fillMaxWidth()) {
                Text(if (target == null) "Use the defaults" else "Stop linking")
            }
        }
    }
    if (confirming && source != null && text != null) AlertDialog(
        onDismissRequest = { confirming = false },
        title = { Text(text.confirmTitle) },
        text = { Text(text.confirmMessage) },
        confirmButton = {
            TextButton(onClick = { confirming = false; apply(AddonChoice(AddonAction.Replace, source.id)) }) {
                Text("Replace", color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = { TextButton(onClick = { confirming = false }) { Text("Cancel") } },
    )
}

/** How many add-ons a profile uses, or null until known. Only used for wording, so failures stay quiet. */
@Composable
internal fun addonCountState(profileId: String?, api: ConduitApi, baseUrl: String, token: String): Int? {
    val count by produceState<Int?>(null, profileId) {
        value = null
        if (profileId != null) value = try {
            api.addonCount(baseUrl, token, profileId)
        } catch (cause: CancellationException) {
            throw cause
        } catch (_: Exception) {
            null
        }
    }
    return count
}

@Composable
private fun SourceAvatar(profile: ProfileSummary) {
    val color = profile.avatarColor?.let(::profileColor) ?: MaterialTheme.colorScheme.primary
    Box(Modifier.size(24.dp).clip(CircleShape).background(color), contentAlignment = Alignment.Center) {
        if (!profile.avatarUrl.isNullOrBlank()) AsyncImage(profile.avatarUrl, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else Text(
            profile.name.take(1).uppercase(),
            color = if (color.luminance() > .45f) Color.Black else Color.White,
            style = MaterialTheme.typography.labelMedium,
            fontWeight = FontWeight.Bold,
        )
    }
}
