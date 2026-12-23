package media.conduit.mobile.tv

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import media.conduit.mobile.TvShellModel
import media.conduit.mobile.account.AddonAction
import media.conduit.mobile.account.AddonActionText
import media.conduit.mobile.account.AddonChoice
import media.conduit.mobile.account.ProfileSummary
import media.conduit.mobile.account.addonActions
import media.conduit.mobile.account.addonProfiles
import media.conduit.mobile.account.addonSource
import media.conduit.mobile.account.describeAddonSource
import media.conduit.mobile.addonCountState
import media.conduit.mobile.requestFocusWhenReady

private const val KEEP_OWN = "own"

/**
 * The add-ons row of a profile: pick a source, then what to do with it. An existing [target] changes
 * on the server right away; a new profile (null) only reports the choice to create it with.
 */
@Composable
internal fun TvAddonSourceRow(
    model: TvShellModel,
    target: ProfileSummary?,
    choice: AddonChoice? = null,
    onChosen: (AddonChoice?) -> Unit = {},
) {
    val scope = rememberCoroutineScope()
    val profiles = model.account.bootstrap.addonProfiles(target)
    val current = target?.let { addonSource(it, profiles) }?.let { AddonChoice(AddonAction.Link, it.id) } ?: choice
    val available = profiles.filter { source ->
        addonActions(target, source, profiles).any { AddonChoice(it, source.id) != current }
    }
    var choosingSource by remember { mutableStateOf(false) }
    var source by remember { mutableStateOf<ProfileSummary?>(null) }
    var pending by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    fun apply(next: AddonChoice?) {
        source = null
        if (target == null) return onChosen(next)
        val endpoint = model.state.endpoint ?: return
        if (pending) return
        scope.launch {
            pending = true
            error = null
            try {
                model.api.applyAddonChoice(endpoint.baseUrl, model.account.session.token, target.id, next, profiles)
                model.onProfilesChanged(null)
                model.onRefresh()
            } catch (cause: CancellationException) {
                throw cause
            } catch (cause: Exception) {
                error = cause.message ?: "Unable to change add-ons"
            }
            pending = false
        }
    }

    TvSettingRow(
        "Add-ons",
        describeAddonSource(target, choice, profiles),
        // Stays focusable while saving, so focus is not lost.
        onClick = { if (!pending) choosingSource = true },
        value = if (pending) "Saving…" else if (current != null || available.isNotEmpty()) "Change" else null,
        enabled = current != null || available.isNotEmpty(),
    )
    error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 14.dp)) }

    if (choosingSource) {
        val stop = if (target == null) "Use the defaults" else "Stop linking"
        TvOptionDialog(
            "Use add-ons from",
            available.map { it.id to it.name } + listOfNotNull((KEEP_OWN to stop).takeIf { current != null }),
            current?.sourceId,
            onSelect = { id ->
                choosingSource = false
                if (id == KEEP_OWN) apply(null) else source = available.firstOrNull { it.id == id }
            },
            onDismiss = { choosingSource = false },
        )
    }
    source?.let { from ->
        TvAddonActionDialog(model, target, from, profiles, current, onApply = ::apply, onDismiss = { source = null })
    }
}

@Composable
private fun TvAddonActionDialog(
    model: TvShellModel,
    target: ProfileSummary?,
    source: ProfileSummary,
    profiles: List<ProfileSummary>,
    current: AddonChoice?,
    onApply: (AddonChoice) -> Unit,
    onDismiss: () -> Unit,
) {
    val linked = target != null && current != null
    val baseUrl = model.state.endpoint?.baseUrl.orEmpty()
    val token = model.account.session.token
    val text = AddonActionText(
        target, source, linked,
        targetCount = addonCountState(target?.id.takeIf { !linked }, model.api, baseUrl, token),
        sourceCount = addonCountState(source.id, model.api, baseUrl, token),
    )
    var confirming by remember { mutableStateOf(false) }
    if (confirming) return TvConfirmDialog(
        title = text.confirmTitle,
        message = text.confirmMessage,
        confirmLabel = "Replace",
        onConfirm = { onApply(AddonChoice(AddonAction.Replace, source.id)) },
        onDismiss = onDismiss,
    )
    val first = remember { FocusRequester() }
    val shape = RoundedCornerShape(16.dp)
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        LaunchedEffect(Unit) { first.requestFocusWhenReady() }
        Column(
            Modifier.width(440.dp).background(Color(0xFF18181B), shape).border(1.dp, TvColors.Hairline, shape).padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            TvSectionLabel("Use ${source.name}'s add-ons for ${target?.name ?: "the new profile"}", Modifier.padding(start = 14.dp, top = 4.dp, bottom = 4.dp))
            addonActions(target, source, profiles).map { AddonChoice(it, source.id) }.filter { it != current }.forEachIndexed { index, option ->
                TvSettingRow(
                    text.title(option.action),
                    text.detail(option.action),
                    onClick = { if (option.action == AddonAction.Replace) confirming = true else onApply(option) },
                    modifier = if (index == 0) Modifier.focusRequester(first) else Modifier,
                    destructive = option.action == AddonAction.Replace,
                )
            }
        }
    }
}
