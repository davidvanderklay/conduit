package media.conduit.mobile.tv

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Backspace
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.launch
import media.conduit.mobile.PinForm
import media.conduit.mobile.PlatformBackHandler
import media.conduit.mobile.ProfileLockForm
import media.conduit.mobile.ProfileLockIcon
import media.conduit.mobile.ProfileLockModel
import media.conduit.mobile.TvShellModel
import media.conduit.mobile.account.LocalProfileLocks
import media.conduit.mobile.account.NO_PASSWORD_HINT
import media.conduit.mobile.account.PIN_LENGTH
import media.conduit.mobile.account.PinTarget
import media.conduit.mobile.account.ProfileSummary
import media.conduit.mobile.account.pinDigits
import media.conduit.mobile.account.pinTargets
import media.conduit.mobile.rememberProfileLockForm
import media.conduit.mobile.requestFocusWhenReady

private val numberKeys = listOf(
    Key.Zero to Key.NumPad0, Key.One to Key.NumPad1, Key.Two to Key.NumPad2, Key.Three to Key.NumPad3, Key.Four to Key.NumPad4,
    Key.Five to Key.NumPad5, Key.Six to Key.NumPad6, Key.Seven to Key.NumPad7, Key.Eight to Key.NumPad8, Key.Nine to Key.NumPad9,
)

/** Asks for a profile's PIN with a keypad for the D-pad. Remotes with number keys can type it. */
@Composable
internal fun TvProfileLock(model: ProfileLockModel) {
    val form = rememberProfileLockForm(model)
    val focus = remember { FocusRequester() }
    LaunchedEffect(form, form.forgot) { focus.requestFocusWhenReady() }
    PlatformBackHandler(enabled = form.forgot, onBack = form::toggleForgot)
    Row(
        Modifier.fillMaxSize().background(Color(0xFF09090B)).padding(horizontal = 80.dp, vertical = TvSpacing.Edge)
            .onPreviewKeyEvent { event ->
                val digit = numberKeys.indexOfFirst { event.key == it.first || event.key == it.second }
                if (form.forgot || digit < 0) return@onPreviewKeyEvent false
                if (event.type == KeyEventType.KeyDown) form.enterPin(form.pin + digit)
                true
            },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(56.dp, Alignment.CenterHorizontally),
    ) {
        Column(Modifier.width(320.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            TvAvatar(model.profile, 88.dp)
            Text(model.profile.name, color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (model.others.isNotEmpty()) {
                TvSectionLabel("Switch profile", Modifier.padding(top = 12.dp))
                // Four to a line, which keeps every profile on screen.
                model.others.chunked(4).forEach { line ->
                    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) { line.forEach { TvOtherProfile(it) { model.onSelect(it.id) } } }
                }
            }
            TvButton("Sign out", onClick = model.onSignOut)
        }
        Column(Modifier.width(300.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
            if (form.forgot) {
                TvTextField(
                    form.password, { form.password = it }, "Account password", Modifier.fillMaxWidth().focusRequester(focus),
                    password = true, keyboardType = KeyboardType.Password, imeAction = ImeAction.Done, onImeAction = form::openWithPassword,
                )
                Text("Then change the PIN in Settings. $NO_PASSWORD_HINT", color = TvColors.Muted, style = MaterialTheme.typography.bodySmall)
                TvButton("Open profile", onClick = form::openWithPassword, primary = true, enabled = !form.pending, modifier = Modifier.fillMaxWidth())
            } else TvKeypad(form, focus)
            Text(form.error.orEmpty(), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium, minLines = 1)
            TvButton(if (form.forgot) "Enter PIN" else "Forgot PIN?", onClick = form::toggleForgot)
        }
    }
}

@Composable
private fun TvKeypad(form: ProfileLockForm, first: FocusRequester) {
    Text("Enter PIN", color = TvColors.Muted, style = MaterialTheme.typography.bodyMedium)
    Row(Modifier.padding(bottom = 6.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        repeat(PIN_LENGTH) { index ->
            Box(Modifier.size(14.dp).background(if (index < form.pin.length) TvColors.Amber else TvColors.ControlFocused, CircleShape))
        }
    }
    listOf("123", "456", "789", " 0<").forEach { line ->
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            line.forEach { key ->
                val size = Modifier.width(64.dp)
                if (key == ' ') Box(size)
                else TvFocusable(
                    onClick = { form.enterPin(if (key == '<') form.pin.dropLast(1) else form.pin + key) },
                    container = { if (it) TvColors.ControlFocused else TvColors.Control },
                    modifier = if (key == '5') size.focusRequester(first) else size,
                ) {
                    Box(Modifier.align(Alignment.Center).padding(vertical = 10.dp).size(28.dp), contentAlignment = Alignment.Center) {
                        if (key == '<') Icon(Icons.AutoMirrored.Rounded.Backspace, "Delete", tint = Color.White, modifier = Modifier.size(20.dp))
                        else Text(key.toString(), color = Color.White, style = MaterialTheme.typography.titleLarge)
                    }
                }
            }
        }
    }
}

@Composable
private fun TvOtherProfile(profile: ProfileSummary, onClick: () -> Unit) {
    TvFocusable(onClick = onClick, shape = RoundedCornerShape(12.dp)) {
        Column(Modifier.padding(8.dp).width(60.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp)) {
            TvAvatar(profile, 44.dp)
            TvProfileName(profile, MaterialTheme.typography.labelMedium)
        }
    }
}

/** A profile's name, with a lock when it needs a PIN. */
@Composable
internal fun TvProfileName(profile: ProfileSummary, style: androidx.compose.ui.text.TextStyle = androidx.compose.material3.LocalTextStyle.current) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(profile.name, color = Color.White, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, style = style, modifier = Modifier.weight(1f, fill = false))
        if (profile.lock != null) ProfileLockIcon(tint = TvColors.Muted)
    }
}

/** The profile's PIN and the parental PIN, in the profile editor. Nothing on servers without PINs. */
@Composable
internal fun TvPinRows(model: TvShellModel, profile: ProfileSummary?) {
    val locks = LocalProfileLocks.current
    var editing by remember { mutableStateOf<PinTarget?>(null) }
    pinTargets(model.account.bootstrap, profile).forEach { target ->
        TvSettingRow(target.title, target.description, onClick = { editing = target }, value = if (target.exists) "Change" else "Set")
    }
    editing?.let { target ->
        TvPinDialog(
            target,
            onSubmit = { form, remove ->
                form.submit(remove, model.api, model.account, locks, model.activeProfile?.id).also { if (it) model.onProfilesChanged(null) }
            },
            onDismiss = { editing = null },
        )
    }
}

@Composable
private fun TvPinDialog(target: PinTarget, onSubmit: suspend (form: PinForm, remove: Boolean) -> Boolean, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val form = remember(target.path) { PinForm(target) }
    val first = remember { FocusRequester() }
    val save = remember { FocusRequester() }
    fun submit(remove: Boolean) { scope.launch { if (onSubmit(form, remove)) onDismiss() } }
    Dialog(onDismissRequest = { if (!form.pending) onDismiss() }, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        LaunchedEffect(form.withPassword) { first.requestFocusWhenReady() }
        Column(
            Modifier.width(420.dp).background(Color(0xFF18181B), RoundedCornerShape(16.dp))
                .border(1.dp, TvColors.Hairline, RoundedCornerShape(16.dp)).padding(22.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(target.title, color = Color.White, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
            val firstField = Modifier.fillMaxWidth().focusRequester(first)
            if (form.withPin) TvPinField(form.current, target.currentLabel, firstField) { form.current = it }
            if (form.withPassword) {
                TvTextField(form.password, { form.password = it }, "Account password", firstField, password = true, keyboardType = KeyboardType.Password)
                Text(NO_PASSWORD_HINT, color = TvColors.Muted, style = MaterialTheme.typography.bodySmall)
            }
            TvPinField(
                form.new, "New PIN, 4 digits",
                // Down from this wide field would otherwise land on a button nearer its center.
                (if (form.withPin || form.withPassword) Modifier.fillMaxWidth() else firstField)
                    .focusProperties { down = if (form.canSave) save else FocusRequester.Default },
            ) { form.new = it }
            form.error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TvButton("Save PIN", onClick = { submit(remove = false) }, primary = true, enabled = form.canSave, modifier = Modifier.focusRequester(save))
                TvButton("Cancel", onClick = onDismiss, enabled = !form.pending)
                if (target.exists) TvButton("Remove PIN", onClick = { submit(remove = true) }, enabled = form.canRemove)
            }
            if (target.asksForPin) TvButton(if (form.forgot) "Use PIN" else "Forgot PIN?", onClick = { form.forgot = !form.forgot; form.error = null })
        }
    }
}

@Composable
internal fun TvPinField(value: String, label: String, modifier: Modifier = Modifier, onChange: (String) -> Unit) =
    TvTextField(value, { onChange(pinDigits(it)) }, label, modifier, password = true, keyboardType = KeyboardType.NumberPassword, imeAction = ImeAction.Done)
