package media.conduit.mobile

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import media.conduit.mobile.account.AccountStatus
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.LocalProfileLocks
import media.conduit.mobile.account.NO_PASSWORD_HINT
import media.conduit.mobile.account.PIN_LENGTH
import media.conduit.mobile.account.PinProof
import media.conduit.mobile.account.PinTarget
import media.conduit.mobile.account.ProfileLocks
import media.conduit.mobile.account.ProfileSummary
import media.conduit.mobile.account.ServerRequestException
import media.conduit.mobile.account.pinDigits
import media.conduit.mobile.account.pinTargets

/** Shows the app once the active profile is open, and asks for its PIN until then. */
@Composable
internal fun ProfileGate(
    locks: ProfileLocks,
    account: AccountStatus.SignedIn,
    activeProfileId: String?,
    onSelect: (String) -> Unit,
    /** Refreshes the account, since another device may have given the profile a PIN. */
    onSwitched: () -> Unit,
    onSignOut: () -> Unit,
    onAuthenticationRequired: () -> Unit,
    content: @Composable () -> Unit,
) {
    val profiles = account.bootstrap.households.flatMap { it.profiles }
    val active = profiles.firstOrNull { it.id == activeProfileId } ?: profiles.firstOrNull()
    var shownId by remember { mutableStateOf(active?.id) }
    LaunchedEffect(active?.id) {
        // Going back to a profile asks for its PIN again.
        active?.let { locks.leaveAllBut(it.id) }
        if (shownId != active?.id) {
            shownId = active?.id
            onSwitched()
        }
    }
    if (active == null || !locks.isLocked(active)) return content()
    val model = remember(active, profiles, account.session) {
        ProfileLockModel(
            profile = active,
            others = profiles.filter { it.id != active.id },
            onUnlock = {
                try {
                    locks.unlock(account.session.serverBaseUrl, account.session.token, active, it)
                } catch (cause: ServerRequestException) {
                    if (cause.statusCode == 401) onAuthenticationRequired()
                    throw cause
                }
            },
            onSelect = onSelect,
            onSignOut = onSignOut,
        )
    }
    val tv = LocalTvPresentation.current
    // Leaving for another profile cancels an unlock that is still running.
    key(active.id) { if (tv != null) tv.ProfileLock(model) else ProfileLockScreen(model) }
}

internal class ProfileLockModel(
    val profile: ProfileSummary,
    val others: List<ProfileSummary>,
    /** Throws what to tell the user. */
    val onUnlock: suspend (PinProof) -> Unit,
    val onSelect: (String) -> Unit,
    val onSignOut: () -> Unit,
)

/** What a lock screen holds, shared by phone and TV. */
internal class ProfileLockForm(private val model: ProfileLockModel, private val scope: CoroutineScope) {
    var pin by mutableStateOf("")
        private set
    var password by mutableStateOf("")
    var forgot by mutableStateOf(false)
        private set
    var pending by mutableStateOf(false)
        private set
    var error by mutableStateOf<String?>(null)
        private set

    /** The last digit opens the profile. */
    fun enterPin(text: String) {
        if (pending) return
        pin = pinDigits(text)
        if (pin.length == PIN_LENGTH) open(PinProof.Pin(pin))
    }

    fun openWithPassword() = open(PinProof.Password(password))

    fun toggleForgot() {
        forgot = !forgot
        error = null
    }

    private fun open(proof: PinProof) {
        if (pending) return
        pending = true
        error = null
        scope.launch {
            try {
                model.onUnlock(proof)
            } catch (cause: CancellationException) {
                throw cause
            } catch (cause: Exception) {
                error = cause.message ?: "Could not open this profile"
                pin = ""
            } finally {
                pending = false
            }
        }
    }
}

@Composable
internal fun rememberProfileLockForm(model: ProfileLockModel): ProfileLockForm {
    val scope = rememberCoroutineScope()
    return remember(model) { ProfileLockForm(model, scope) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ProfileLockScreen(model: ProfileLockModel) {
    val form = rememberProfileLockForm(model)
    val focus = remember { FocusRequester() }
    LaunchedEffect(form, form.forgot) { focus.requestFocusWhenReady() }

    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.safeDrawingPadding().imePadding().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 48.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            ProfileAvatar(model.profile, 96)
            Text(model.profile.name, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 14.dp, bottom = 18.dp))
            if (form.forgot) {
                OutlinedTextField(
                    form.password, { form.password = it }, label = { Text("Account password") }, singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { form.openWithPassword() }),
                    modifier = Modifier.widthIn(max = 360.dp).fillMaxWidth().focusRequester(focus),
                )
                Text("Then change the PIN in Settings. $NO_PASSWORD_HINT", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.widthIn(max = 360.dp).padding(vertical = 10.dp))
                Button(onClick = form::openWithPassword, enabled = !form.pending, modifier = Modifier.widthIn(max = 360.dp).fillMaxWidth()) { Text("Open profile") }
            } else {
                PinField(form.pin, "PIN", Modifier.width(168.dp).focusRequester(focus), form::enterPin)
            }
            Text(form.error.orEmpty(), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 10.dp))
            TextButton(onClick = form::toggleForgot) { Text(if (form.forgot) "Enter PIN" else "Forgot PIN?") }
            Spacer(Modifier.height(20.dp))
            FlowRow(horizontalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterHorizontally), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                model.others.forEach { other ->
                    Column(Modifier.width(84.dp).clickable { model.onSelect(other.id) }, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        ProfileAvatar(other, 56)
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(other.name, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
                            if (other.lock != null) ProfileLockIcon()
                        }
                    }
                }
            }
            TextButton(onClick = model.onSignOut, modifier = Modifier.padding(top = 20.dp)) { Text("Sign out", color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    }
}

@Composable
internal fun ProfileLockIcon(size: Dp = 12.dp, tint: Color = MaterialTheme.colorScheme.onSurfaceVariant) =
    Icon(Icons.Rounded.Lock, "Needs a PIN", tint = tint, modifier = Modifier.size(size))

@Composable
internal fun PinField(value: String, label: String, modifier: Modifier = Modifier, onChange: (String) -> Unit) =
    OutlinedTextField(
        value, { onChange(pinDigits(it)) }, label = { Text(label) }, singleLine = true,
        visualTransformation = PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
        modifier = modifier,
    )

/** What a PIN form holds, shared by the phone and TV dialogs. */
internal class PinForm(val target: PinTarget) {
    var current by mutableStateOf("")
    var password by mutableStateOf("")
    var new by mutableStateOf("")
    var forgot by mutableStateOf(false)
    var pending by mutableStateOf(false)
    var error by mutableStateOf<String?>(null)

    val withPassword get() = target.needsPassword || forgot
    val withPin get() = target.asksForPin && !withPassword
    val canRemove get() = !pending && target.exists && (!withPin || current.length == PIN_LENGTH)
    val canSave get() = !pending && new.length == PIN_LENGTH && (!withPin || current.length == PIN_LENGTH)

    /** Saves the new PIN, or removes the one there is. Returns whether it worked. */
    suspend fun submit(remove: Boolean, api: ConduitApi, account: AccountStatus.SignedIn, locks: ProfileLocks?, activeProfileId: String?): Boolean {
        pending = true
        error = null
        // The field can change while the server answers.
        val pin = new.takeUnless { remove }
        try {
            val proof = when {
                withPassword -> PinProof.Password(password)
                withPin -> PinProof.Pin(current)
                else -> PinProof.None
            }
            val profiles = api.savePin(account.session.serverBaseUrl, account.session.token, target.path, pin, proof)
            // Whoever just changed a PIN that opens the active profile stays in it.
            profiles.firstOrNull { it.id == activeProfileId && target.profileId in listOf(null, it.id) }?.let {
                locks?.markOpen(it)
                if (pin != null) locks?.remember(it, pin)
            }
            return true
        } catch (cause: CancellationException) {
            throw cause
        } catch (cause: Exception) {
            error = cause.message ?: "Could not save the PIN"
            return false
        } finally {
            pending = false
        }
    }
}

@Composable
internal fun PinDialog(target: PinTarget, onSubmit: suspend (form: PinForm, remove: Boolean) -> Boolean, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val form = remember(target.path) { PinForm(target) }
    fun submit(remove: Boolean) { scope.launch { if (onSubmit(form, remove)) onDismiss() } }
    AlertDialog(
        onDismissRequest = { if (!form.pending) onDismiss() },
        title = { Text(target.title) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (form.withPin) PinField(form.current, target.currentLabel, Modifier.fillMaxWidth()) { form.current = it }
                if (form.withPassword) {
                    OutlinedTextField(
                        form.password, { form.password = it }, label = { Text("Account password") }, singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Text(NO_PASSWORD_HINT, style = MaterialTheme.typography.bodySmall)
                }
                PinField(form.new, "New PIN, 4 digits", Modifier.fillMaxWidth()) { form.new = it }
                form.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                if (target.asksForPin) TextButton(onClick = { form.forgot = !form.forgot; form.error = null }) { Text(if (form.forgot) "Use PIN" else "Forgot PIN?") }
            }
        },
        confirmButton = { TextButton(onClick = { submit(remove = false) }, enabled = form.canSave) { Text("Save PIN") } },
        dismissButton = {
            Row {
                if (target.exists) TextButton(onClick = { submit(remove = true) }, enabled = form.canRemove) { Text("Remove PIN", color = MaterialTheme.colorScheme.error) }
                TextButton(onClick = onDismiss, enabled = !form.pending) { Text("Cancel") }
            }
        },
    )
}

/** The profile's PIN and the parental PIN, in the profile editor. Nothing on servers without PINs. */
@Composable
internal fun PinSettingsCard(account: AccountStatus.SignedIn, profile: ProfileSummary?, activeProfileId: String?, api: ConduitApi, onChanged: () -> Unit, modifier: Modifier = Modifier) {
    val targets = pinTargets(account.bootstrap, profile).ifEmpty { return }
    val locks = LocalProfileLocks.current
    var editing by remember { mutableStateOf<PinTarget?>(null) }
    Card(modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            targets.forEach { target ->
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Column(Modifier.weight(1f)) {
                        Text(target.title, fontWeight = FontWeight.Medium)
                        Text(target.description, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    OutlinedButton(onClick = { editing = target }) { Text(if (target.exists) "Change" else "Set PIN") }
                }
            }
        }
    }
    editing?.let { target ->
        PinDialog(
            target,
            onSubmit = { form, remove -> form.submit(remove, api, account, locks, activeProfileId).also { if (it) onChanged() } },
            onDismiss = { editing = null },
        )
    }
}
