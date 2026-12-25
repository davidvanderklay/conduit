package media.conduit.mobile

import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.background
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.border
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.VideoLibrary
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.CalendarMonth
import androidx.compose.material.icons.rounded.Public
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.BookmarkRemove
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.automirrored.rounded.Logout
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PictureInPictureAlt
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.People
import androidx.compose.material.icons.rounded.QueueMusic
import androidx.compose.material.icons.rounded.FastForward
import androidx.compose.runtime.*
import androidx.compose.animation.core.animateIntOffsetAsState
import androidx.compose.animation.core.spring
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.layout
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import androidx.compose.ui.window.Dialog
import media.conduit.mobile.downloads.*
import media.conduit.mobile.foundation.*
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.LocalProfileLocks
import media.conduit.mobile.account.ProfileLocks
import media.conduit.mobile.account.SessionVault
import media.conduit.mobile.account.*
import media.conduit.mobile.notifications.EpisodeNotificationEffects
import media.conduit.mobile.notifications.LocalEpisodeNotifications
import media.conduit.mobile.notifications.rememberEpisodeNotifications
import media.conduit.mobile.progressdb.ProgressDatabase
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sqrt
import kotlin.time.Clock
import kotlin.time.Duration.Companion.hours
import coil3.compose.AsyncImage

@Composable
fun App() {
    val services = rememberPlatformServices()
    val television = LocalTvPresentation.current != null
    val preferencesRepository = remember(services.settings) { DevicePreferencesRepository(services.settings, television) }
    val initialPreferences = remember(preferencesRepository, services.info.name) {
        val loaded = preferencesRepository.load()
        val normalized = loaded.normalizedForPlatform(services.info.name)
        if (normalized != loaded) preferencesRepository.save(normalized)
        normalized
    }
    var preferences by remember { mutableStateOf(initialPreferences) }
    val updatePreferences: (DevicePreferences) -> Unit = { preferences = preferencesRepository.save(it) }
    SideEffect {
        DiagnosticLogStore.setDebugLoggingEnabled(preferences.debugLogging)
        p2pPermitted = preferences.p2pEnabled
    }
    val accessibility = rememberSystemAccessibility()
    CompositionLocalProvider(
        LocalReducedMotion provides (preferences.reduceAnimations || accessibility.reduceMotion),
        LocalScreenReader provides accessibility.screenReader,
        LocalPosterTitles provides preferences.posterTitles,
        LocalPosterRatings provides preferences.posterRatings,
        LocalHomeHero provides preferences.homeHero,
    ) {
    PicturesFadeIn()
    ConduitTheme(preferences.amoledBlack, preferences.accentColor) {
        val store = remember(services.settings, services.secure) {
            AppStore(services.settings, SessionVault(services.secure))
        }
        var state by remember { mutableStateOf(store.state) }
        val dispatch: (AppAction) -> Unit = { state = store.dispatch(it) }

        // iPadOS can report zero status-bar insets to the embedded Compose
        // controller. Apply the host-published inset once at the app root so
        // setup and authentication screens receive the same safe-area rule as
        // the signed-in shell.
        val density = LocalDensity.current
        val bridgedTopPx = with(density) { PlatformSafeArea.topInset.toPx() }
        val systemTopPx = WindowInsets.statusBars.getTop(density)
        val missingTopInset = with(density) { (bridgedTopPx - systemTopPx).coerceAtLeast(0f).toDp() }
        Box(Modifier.fillMaxSize().dismissKeyboardOnOutsideTouch().padding(top = missingTopInset)) {
            if (state.endpoint == null) {
                ServerSetup(state, dispatch)
            } else {
                key(state.endpoint?.baseUrl) { AccountGate(state, services, preferences, updatePreferences, dispatch) }
            }
        }
    }
}
}

@Composable
private fun AccountGate(
    state: AppState,
    services: PlatformServices,
    preferences: DevicePreferences,
    onPreferencesChanged: (DevicePreferences) -> Unit,
    dispatch: (AppAction) -> Unit,
) {
    val progressDatabase = rememberProgressDatabase()
    val downloads = rememberDownloads()
    val endpoint = state.endpoint ?: return
    val api = remember(endpoint.baseUrl) { ConduitApi() }
    val sessionVault = remember(services.secure) { SessionVault(services.secure) }
    val repository = remember(api, sessionVault) { AccountRepository(api, sessionVault) }
    val locks = remember(api, services.secure) { ProfileLocks(api, services.secure) }
    val authenticationCache = remember(services.settings) { AuthenticationConfigurationCache(services.settings) }
    val cachedAuthentication = remember(endpoint.baseUrl) { authenticationCache.load(endpoint.baseUrl) }
    val hasStoredSession = remember(endpoint.baseUrl) { repository.hasStoredSession(endpoint.baseUrl) }
    val cachedAccount = remember(endpoint.baseUrl) { repository.cachedAccount(endpoint.baseUrl) }
    val discoveryPlaceholder = remember {
        AuthenticationConfiguration(
            needsOwner = false,
            localRegistration = false,
            oidc = OidcConfiguration(enabled = false),
        )
    }
    val oauthPlatform = rememberMobileOAuthPlatform()
    val accountScope = rememberCoroutineScope()
    val lifecycleMutex = remember(repository) { Mutex() }
    var account by remember(endpoint.baseUrl) {
        mutableStateOf<AccountStatus>(
            cachedAccount ?: if (hasStoredSession) AccountStatus.Loading
            else AccountStatus.SignedOut(cachedAuthentication ?: discoveryPlaceholder),
        )
    }
    var restoreStarted by remember(endpoint.baseUrl) { mutableStateOf(false) }
    var restoreJob by remember(repository) { mutableStateOf<kotlinx.coroutines.Job?>(null) }
    var authenticationLoading by remember(endpoint.baseUrl) { mutableStateOf(!hasStoredSession) }
    var authenticationReady by remember(endpoint.baseUrl) { mutableStateOf(cachedAuthentication != null) }
    var authenticationError by remember(endpoint.baseUrl) { mutableStateOf<String?>(null) }
    var handledCallback by remember(endpoint.baseUrl) { mutableStateOf<String?>(null) }
    var oauthPending by remember(endpoint.baseUrl) { mutableStateOf(repository.hasPendingOAuth(endpoint.baseUrl)) }
    var oauthLaunching by remember(endpoint.baseUrl) { mutableStateOf(false) }
    DisposableEffect(api) { onDispose(api::close) }
    LaunchedEffect(repository) {
        if (restoreStarted) return@LaunchedEffect
        restoreStarted = true
        restoreJob = coroutineContext[kotlinx.coroutines.Job]
        lifecycleMutex.withLock {
            if (hasStoredSession) {
                account = repository.restore(endpoint)
                (account as? AccountStatus.SignedOut)?.authentication?.let { configuration ->
                    authenticationCache.save(endpoint.baseUrl, configuration)
                    authenticationReady = true
                }
            } else {
                runCatching { repository.discoverAuthentication(endpoint) }
                    .onSuccess { configuration ->
                        authenticationCache.save(endpoint.baseUrl, configuration)
                        account = AccountStatus.SignedOut(configuration)
                        authenticationReady = true
                    }
                    .onFailure { cause ->
                        authenticationError = cause.message ?: "Unable to reach this server"
                    }
                authenticationLoading = false
            }
            oauthPending = repository.hasPendingOAuth(endpoint.baseUrl)
        }
    }
    // Restore refreshes the saved expiry at launch; this keeps it current while the app stays open.
    LaunchedEffect((account as? AccountStatus.SignedIn)?.session?.token) {
        val session = (account as? AccountStatus.SignedIn)?.session ?: return@LaunchedEffect
        while (true) {
            delay(1.hours)
            repository.refreshExpiry(session)
        }
    }
    LaunchedEffect(oauthPlatform.callbackUrl) {
        val callback = oauthPlatform.callbackUrl ?: return@LaunchedEffect
        if (callback == handledCallback) {
            oauthPlatform.consumeCallback()
            return@LaunchedEffect
        }
        lifecycleMutex.withLock {
            if (callback == handledCallback) {
                oauthPlatform.consumeCallback()
                return@withLock
            }
            if (!repository.hasPendingOAuth(endpoint.baseUrl)) {
                handledCallback = callback
                oauthPlatform.consumeCallback()
                LifecycleDiagnostics.event("oauth.callback.ignored", "reason=no-pending-request")
                return@withLock
            }
            oauthLaunching = false
            account = AccountStatus.Loading
            account = repository.completeOAuth(endpoint, callback)
            handledCallback = callback
            oauthPending = repository.hasPendingOAuth(endpoint.baseUrl)
            oauthPlatform.consumeCallback()
        }
    }

    val episodeNotifications = rememberEpisodeNotifications(services, account, state.activeProfileId, preferences.episodeNotifications)

    when (val current = account) {
        AccountStatus.Loading -> ConduitLoadingScreen("CONNECTING TO SERVER")
        is AccountStatus.SignedOut -> SignInScreen(
            endpoint = endpoint,
            authentication = current.authentication,
            initialError = current.error,
            oauthPending = oauthPending,
            oauthLaunching = oauthLaunching,
            authenticationLoading = authenticationLoading,
            authenticationReady = authenticationReady,
            authenticationError = authenticationError,
            onRetryAuthentication = {
                if (!authenticationLoading) {
                    authenticationLoading = true
                    authenticationError = null
                    accountScope.launch {
                        lifecycleMutex.withLock {
                            runCatching { repository.discoverAuthentication(endpoint) }
                                .onSuccess { configuration ->
                                    authenticationCache.save(endpoint.baseUrl, configuration)
                                    account = AccountStatus.SignedOut(configuration)
                                    authenticationReady = true
                                }
                                .onFailure { cause ->
                                    authenticationError = cause.message ?: "Unable to reach this server"
                                }
                            authenticationLoading = false
                        }
                    }
                }
            },
            onSignIn = { email, password ->
                account = AccountStatus.Loading
                accountScope.launch {
                    account = repository.signIn(endpoint, current.authentication, email, password)
                }
            },
            onRegister = { email, password ->
                account = AccountStatus.Loading
                accountScope.launch {
                    account = repository.register(endpoint, current.authentication, email, password)
                }
            },
            onRecover = { email, code, password ->
                account = AccountStatus.Loading
                accountScope.launch { account = repository.recover(endpoint, current.authentication, email, code, password) }
            },
            onOAuth = {
                if (!oauthLaunching) {
                    oauthLaunching = true
                    accountScope.launch {
                        lifecycleMutex.withLock {
                            runCatching {
                                repository.pendingOAuth(endpoint.baseUrl)
                                    ?: repository.startOAuth(endpoint, oauthPlatform.createPkce())
                            }.onSuccess { pending ->
                                oauthPlatform.openSystemBrowser(pending.authorizationUrl)
                            }.onFailure { cause ->
                                account = AccountStatus.SignedOut(
                                    current.authentication,
                                    cause.message ?: "Unable to start OAuth",
                                )
                            }
                        }
                        oauthPending = repository.hasPendingOAuth(endpoint.baseUrl)
                        oauthLaunching = false
                    }
                }
            },
            serverNotice = state.notice,
            onDismissServerNotice = { dispatch(AppAction.DismissNotice) },
            serverError = state.setupError,
            serverPending = state.pendingEndpoint != null,
            onConnectServer = { rawUrl ->
                dispatch(AppAction.SetupInputChanged(rawUrl))
                dispatch(AppAction.ConnectRequested)
                val candidate = if (rawUrl.trimEnd('/') == DefaultServerEndpoint.baseUrl) DefaultServerEndpoint else (ServerEndpointValidator.validate(rawUrl) as? EndpointValidation.Valid)?.endpoint
                if (candidate != null) accountScope.launch {
                    runCatching { api.validate(candidate.baseUrl) }
                        .onSuccess { dispatch(AppAction.ConnectionSucceeded(candidate)) }
                        .onFailure { dispatch(AppAction.ConnectionFailed(it.message ?: "Unable to connect to this conduit server")) }
                }
            },
            onStartTvPairing = { repository.startTvPairing(endpoint, oauthPlatform.createPkce()) },
            onPollTvPairing = { pairing ->
                val signedIn = repository.pollTvPairing(endpoint, pairing)
                if (signedIn != null) account = signedIn
                signedIn != null
            },
        )
        is AccountStatus.SignedIn -> {
            if (current.bootstrap.households.isEmpty()) {
                HouseholdSetup(
                    onCreate = { household, profile ->
                        accountScope.launch {
                            account = repository.createHousehold(endpoint, current, household, profile)
                        }
                    },
                )
            } else {
                val requireAuthentication = {
                    restoreJob?.cancel()
                    sessionVault.clear()
                    account = AccountStatus.SignedOut(cachedAuthentication ?: discoveryPlaceholder, "Your session expired. Sign in again.")
                }
                val signOut: () -> Unit = {
                    // Remove the shell immediately so obsolete UI jobs are cancelled before cleanup.
                    restoreJob?.cancel()
                    account = AccountStatus.Loading
                    val accountId = current.bootstrap.user?.email ?: current.session.token
                    // Before the session, so nothing keeps downloading for an account that is gone.
                    downloads?.removeAccount(profileCacheScope(endpoint.baseUrl, accountId))
                    sessionVault.clear()
                    episodeNotifications?.keepOnlyFor(null)
                    accountScope.launch {
                        val profiles = current.bootstrap.households.flatMap { it.profiles }
                        locks.clear(profiles)
                        val sync = ProfileSyncRepository(api, services.secure, profileCacheScope(endpoint.baseUrl, accountId))
                        val progress = IncrementalProgressRepository(api, progressDatabase)
                        PlaybackProgressOutbox(api, services.secure).clear(endpoint.baseUrl, current.bootstrap.user?.email ?: current.session.token)
                        profiles.forEach { profile ->
                            sync.clear(profile.id)
                            progress.clear(endpoint.baseUrl, accountId, profile.id)
                        }
                        account = AccountStatus.SignedOut(cachedAuthentication ?: discoveryPlaceholder)
                        authenticationLoading = false
                        authenticationReady = cachedAuthentication != null
                        try {
                            api.signOut(endpoint.baseUrl, current.session.token)
                        } catch (cause: Exception) {
                            if (cause is CancellationException) throw cause
                        }
                    }
                }
                val refreshAccount = {
                    // One job at a time, so an older answer never replaces a newer account.
                    if (restoreJob?.isActive != true) {
                        restoreJob = accountScope.launch { repository.refresh(current)?.let { account = it } }
                    }
                }
                CompositionLocalProvider(LocalProfileLocks provides locks, LocalEpisodeNotifications provides episodeNotifications) {
                    ProfileGate(
                        locks, current, state.activeProfileId,
                        onSelect = { dispatch(AppAction.SelectProfile(it)) },
                        onSwitched = refreshAccount,
                        onSignOut = confirmSignOut(
                            profileCacheScope(endpoint.baseUrl, current.bootstrap.user?.email ?: current.session.token), signOut,
                        ),
                        onAuthenticationRequired = requireAuthentication,
                    ) {
                        AppShell(
                            state = state,
                            platform = services.info,
                            account = current,
                            api = api,
                            secureStore = services.secure,
                            progressDatabase = progressDatabase,
                            titlePlayback = remember(services.settings) { TitlePlaybackRepository(services.settings) },
                            preferences = preferences,
                            onPreferencesChanged = onPreferencesChanged,
                            shareText = services.shareText,
                            dispatch = dispatch,
                            onAuthenticationRequired = requireAuthentication,
                            onSignOutRequested = signOut,
                            onRefreshAccount = refreshAccount,
                            onProfilesChanged = { selectedId ->
                                // Tracked so that signing out cancels it before it can show the account again.
                                restoreJob?.cancel()
                                restoreJob = accountScope.launch {
                                    account = repository.restore(endpoint)
                                    selectedId?.let { dispatch(AppAction.SelectProfile(it)) }
                                }
                            },
                        )
                    }
                }
            }
        }
        is AccountStatus.RecoveryCodes -> RecoveryCodesScreen(
            codes = current.codes,
            onSaved = { account = current.signedIn },
        )
        is AccountStatus.Error -> ConnectionError(
            message = current.message,
            onRetry = {
                account = AccountStatus.Loading
                accountScope.launch {
                    lifecycleMutex.withLock {
                        account = repository.restore(endpoint)
                        (account as? AccountStatus.SignedOut)?.authentication?.let { configuration ->
                            authenticationCache.save(endpoint.baseUrl, configuration)
                            authenticationReady = true
                        }
                        oauthPending = repository.hasPendingOAuth(endpoint.baseUrl)
                    }
                }
            },
            onChangeServer = {
                episodeNotifications?.keepOnlyFor(null)
                dispatch(AppAction.ForgetEndpoint)
            },
        )
    }
}

@Composable
private fun RecoveryCodesScreen(codes: List<String>, onSaved: () -> Unit) {
    LocalTvPresentation.current?.let { it.RecoveryCodes(codes, onSaved); return }
    val clipboard = LocalClipboardManager.current
    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.safeDrawingPadding().verticalScroll(rememberScrollState()).widthIn(max = 560.dp).fillMaxWidth().padding(start = PageGutter, end = PageGutter, top = 6.dp, bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            OnboardingBrand(Modifier.padding(bottom = 4.dp))
            Text("Save your recovery codes", style = OnboardingTitleStyle)
            Text("Each code works once. Keep them off this device.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.offset(y = (-6).dp).widthIn(max = OnboardingCopyWidth))
            Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = RoundedCornerShape(12.dp), modifier = Modifier.fillMaxWidth().padding(top = 6.dp)) {
                // Separators run from the code's text edge to the card's right edge, like settings groups.
                Column(Modifier.padding(start = 16.dp, top = 4.dp, bottom = 4.dp)) {
                    codes.forEachIndexed { index, code ->
                        // Faint separators help track each code across to its copy button.
                        if (index > 0) HorizontalDivider(thickness = 1.dp, color = Color.White.copy(alpha = .06f))
                        Row(Modifier.fillMaxWidth().height(44.dp).padding(end = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text(code, style = MaterialTheme.typography.bodyLarge, fontFamily = FontFamily.Monospace, color = Color.White, modifier = Modifier.weight(1f))
                            // The copied row shows a check for a moment, so you can track which code you took.
                            var copied by remember(code) { mutableStateOf(false) }
                            LaunchedEffect(copied) { if (copied) { kotlinx.coroutines.delay(1500); copied = false } }
                            IconButton(onClick = { clipboard.setText(AnnotatedString(code)); copied = true }) {
                                Icon(if (copied) Icons.Rounded.Check else Icons.Rounded.ContentCopy, if (copied) "Code copied" else "Copy code", tint = if (copied) Color.White else Color(0xFF71717A), modifier = Modifier.size(20.dp))
                            }
                        }
                    }
                }
            }
            // Copy first, then confirm: the amber action ends the step.
            FilledTonalButton(onClick = { clipboard.setText(AnnotatedString(codes.joinToString("\n"))) }, modifier = Modifier.padding(top = 12.dp).fillMaxWidth().height(PrimaryButtonHeight), shape = RoundedCornerShape(12.dp), colors = ButtonDefaults.filledTonalButtonColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHighest, contentColor = MaterialTheme.colorScheme.onSurface)) { Icon(Icons.Rounded.ContentCopy, null, Modifier.size(18.dp)); Spacer(Modifier.width(8.dp)); Text("Copy all codes") }
            Button(onClick = onSaved, modifier = Modifier.fillMaxWidth().height(PrimaryButtonHeight), shape = RoundedCornerShape(12.dp)) {
                Text("I saved these codes", fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

@Composable
private fun HouseholdSetup(onCreate: (String, String) -> Unit) {
    LocalTvPresentation.current?.let { it.HouseholdSetup(onCreate); return }
    var household by remember { mutableStateOf("Home") }
    var profile by remember { mutableStateOf("") }
    var pending by remember { mutableStateOf(false) }
    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.safeDrawingPadding().widthIn(max = 560.dp).fillMaxWidth().padding(start = PageGutter, end = PageGutter, top = 6.dp, bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            OnboardingBrand(Modifier.padding(bottom = 4.dp))
            Text("Create your household", style = OnboardingTitleStyle)
            Text("Profiles, add-ons, and progress sync to this server.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.offset(y = (-6).dp).padding(bottom = 6.dp).widthIn(max = OnboardingCopyWidth))
            TextField(
                household, { household = it }, label = { Text("Household name") },
                singleLine = true, shape = RoundedCornerShape(12.dp), colors = conduitFilledFieldColors(), modifier = Modifier.fillMaxWidth(),
            )
            TextField(
                profile, { profile = it }, label = { Text("Your profile name") },
                singleLine = true, shape = RoundedCornerShape(12.dp), colors = conduitFilledFieldColors(), modifier = Modifier.fillMaxWidth(),
            )
            Button(
                enabled = !pending && household.isNotBlank() && profile.isNotBlank(),
                onClick = {
                    pending = true
                    onCreate(household, profile)
                },
                modifier = Modifier.fillMaxWidth().padding(top = 4.dp).height(PrimaryButtonHeight),
                shape = RoundedCornerShape(12.dp),
            ) { Text(if (pending) "Creating…" else "Create household", fontWeight = FontWeight.SemiBold) }
        }
    }
}

private val OnboardingHeaderHeight = 48.dp

/** Profile menu command text: 15sp regular, so commands stay quieter than the active profile. */
private val MenuLabelStyle: androidx.compose.ui.text.TextStyle
    @Composable get() = SettingsTitleStyle

/** One measure for every onboarding subtitle, so the four steps wrap alike. */
private val OnboardingCopyWidth = 440.dp

@Composable
private fun OnboardingLink(lead: String, action: String) {
    Text(
        buildAnnotatedString {
            withStyle(SpanStyle(color = MaterialTheme.colorScheme.onSurfaceVariant)) { append("$lead ") }
            withStyle(SpanStyle(color = MaterialTheme.colorScheme.onSurface, fontWeight = FontWeight.SemiBold, textDecoration = androidx.compose.ui.text.style.TextDecoration.Underline)) { append(action) }
        },
        style = MaterialTheme.typography.bodyMedium,
        textAlign = TextAlign.Center,
    )
}

/** Mark and wordmark at the top of every onboarding step, so the flow keeps one anchor. */
@Composable
private fun OnboardingBrand(modifier: Modifier = Modifier) {
    Row(modifier.height(OnboardingHeaderHeight), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        // The mark's amber body is inset in its square; trim that inset from layout so it sits on the gutter.
        ConduitMark(
            Modifier.layout { measurable, constraints ->
                val placeable = measurable.measure(constraints)
                val inset = 8.dp.roundToPx()
                layout(placeable.width - inset, placeable.height) { placeable.place(-inset, 0) }
            }.size(40.dp),
            tile = false,
        )
        // Secondary to the page title below it.
        Text("conduit", color = Color.White, style = MaterialTheme.typography.titleMedium.copy(fontSize = 18.sp), fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun ConduitLoadingScreen(
    label: String,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier.fillMaxSize().background(
            Brush.radialGradient(
                colors = listOf(Color(0xFF1A1405), Color(0xFF080806), Color.Black),
                radius = 720f,
            ),
        ),
    ) {
        Column(
            modifier = Modifier.align(Alignment.Center).offset(y = (-48).dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(22.dp),
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                ConduitMark(Modifier.size(76.dp))
                Text(
                    "conduit",
                    color = Color.White,
                    style = MaterialTheme.typography.headlineMedium,
                    fontWeight = FontWeight.Bold,
                )
            }
            ConduitLoadingIndicator()
        }
        Text(
            label,
            color = Color(0xFF52525B),
            style = MaterialTheme.typography.labelSmall,
            letterSpacing = 1.2.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 36.dp),
        )
    }
}

@Composable
private fun ConduitLoadingIndicator(modifier: Modifier = Modifier) {
    LoadingIndicator(
        modifier = modifier.size(29.dp),
        color = MaterialTheme.colorScheme.primary,
        trackColor = Color.White.copy(alpha = .12f),
        strokeWidth = 3.dp,
        strokeCap = StrokeCap.Round,
    )
}

@Composable
private fun SignInScreen(
    endpoint: ServerEndpoint,
    authentication: AuthenticationConfiguration,
    initialError: String?,
    oauthPending: Boolean,
    oauthLaunching: Boolean,
    authenticationLoading: Boolean,
    authenticationReady: Boolean,
    authenticationError: String?,
    onRetryAuthentication: () -> Unit,
    onSignIn: (String, String) -> Unit,
    onRegister: (String, String) -> Unit,
    onRecover: (String, String, String) -> Unit,
    onOAuth: () -> Unit,
    serverNotice: String?,
    onDismissServerNotice: () -> Unit,
    serverError: String?,
    serverPending: Boolean,
    onConnectServer: (String) -> Unit,
    onStartTvPairing: suspend () -> TvPairing,
    onPollTvPairing: suspend (TvPairing) -> Boolean,
) {
    LocalTvPresentation.current?.let { tv ->
        LaunchedEffect(serverNotice) { if (serverNotice != null) onDismissServerNotice() }
        tv.SignIn(
            TvSignInModel(
                endpoint = endpoint,
                authentication = authentication,
                error = initialError,
                authenticationLoading = authenticationLoading,
                authenticationReady = authenticationReady,
                authenticationError = authenticationError,
                onRetryAuthentication = onRetryAuthentication,
                onSignIn = onSignIn,
                onRegister = onRegister,
                onRecover = onRecover,
                serverError = serverError,
                serverPending = serverPending,
                onConnectServer = onConnectServer,
                onStartPairing = onStartTvPairing,
                onPollPairing = onPollTvPairing,
            ),
        )
        return
    }
    var email by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var error by remember(initialError) { mutableStateOf(initialError) }
    var pending by remember(initialError) { mutableStateOf(false) }
    var registering by remember { mutableStateOf(authentication.needsOwner) }
    var recovering by remember { mutableStateOf(false) }
    var recoveryCode by remember { mutableStateOf("") }
    var showServerDialog by remember { mutableStateOf(false) }
    val serverSnackbar = remember { SnackbarHostState() }
    var useDefault by remember(endpoint.baseUrl) { mutableStateOf(endpoint == DefaultServerEndpoint) }
    var customServer by remember(endpoint.baseUrl) { mutableStateOf(if (endpoint == DefaultServerEndpoint) "" else endpoint.baseUrl) }
    LaunchedEffect(authentication.needsOwner) {
        if (authentication.needsOwner) registering = true
    }
    LaunchedEffect(endpoint.baseUrl) {
        showServerDialog = false
    }
    LaunchedEffect(serverNotice) {
        val notice = serverNotice ?: return@LaunchedEffect
        showServerDialog = false
        serverSnackbar.showSnackbar(notice)
        onDismissServerNotice()
    }
    val form = remember { BringIntoViewRequester() }
    var typing by remember { mutableStateOf(false) }
    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
      BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding(), contentAlignment = Alignment.TopCenter) {
        // What the keyboard leaves. Keeps the button in view with the fields while it opens.
        val room = maxHeight
        LaunchedEffect(typing, room) { if (typing) form.bringIntoView() }
        // At least as tall as the room there is, so the weighted spacers share what the form leaves over.
        Column(Modifier.verticalScroll(rememberScrollState()).widthIn(max = 460.dp).fillMaxWidth().heightIn(min = room).padding(start = PageGutter, end = PageGutter, top = 6.dp, bottom = 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Row(Modifier.fillMaxWidth().padding(bottom = 16.dp).height(OnboardingHeaderHeight), verticalAlignment = Alignment.CenterVertically) {
                OnboardingBrand()
                Spacer(Modifier.weight(1f))
                Surface(onClick = { showServerDialog = true }, shape = RoundedCornerShape(12.dp), color = Color.Transparent, contentColor = Color.White, modifier = Modifier.offset(x = 6.dp)) {
                    Row(Modifier.heightIn(min = 48.dp).padding(start = 8.dp, end = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                        val serverColor = when {
                            authenticationError != null -> MaterialTheme.colorScheme.error
                            authenticationLoading -> Color(0xFFFBBF24)
                            else -> Color(0xFF34D399)
                        }
                        Box(Modifier.size(6.dp).background(serverColor, androidx.compose.foundation.shape.CircleShape))
                        Spacer(Modifier.width(8.dp))
                        Text(if (endpoint == DefaultServerEndpoint) "Default server" else endpoint.label, color = Color(0xFFD4D4D8), style = MaterialTheme.typography.bodySmall.copy(fontSize = 13.sp), fontWeight = FontWeight.Medium, maxLines = 1)
                        Icon(Icons.Rounded.KeyboardArrowDown, null, Modifier.size(18.dp), tint = Color(0xFFD4D4D8))
                    }
                }
            }
            Spacer(Modifier.weight(1f))
            // The form sits directly on the page; heading, subtitle and links center over the full-width fields.
            Box(Modifier.fillMaxWidth()) {
                Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(if (recovering) "Recover your account" else if (registering) if (authentication.needsOwner) "Set up conduit" else "Create your account" else "Welcome back", color = Color.White, style = OnboardingTitleStyle)
            Text(if (recovering) "Enter one of the recovery codes you saved." else if (registering) "Create a private account for this conduit instance." else "Sign in to continue to your household.", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center, modifier = Modifier.offset(y = (-6).dp).padding(bottom = 6.dp).widthIn(max = OnboardingCopyWidth))
            if (authenticationLoading && !authenticationReady) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
                    LoadingIndicator(Modifier.size(17.dp), strokeWidth = 2.dp)
                    Text("Waking server…", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                }
            }
            authenticationError?.let { message ->
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(message, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                    TextButton(onClick = onRetryAuthentication) { Text("Retry") }
                }
            }
            authentication.oidc.takeIf { it.enabled && !recovering }?.let {
                Button(enabled = authenticationReady && !pending && !oauthLaunching, onClick = onOAuth, colors = ButtonDefaults.buttonColors(containerColor = Color.White, contentColor = Color(0xFF202124), disabledContainerColor = Color(0xFFE6E6E6), disabledContentColor = Color(0xFF5F6368)), shape = RoundedCornerShape(12.dp), modifier = Modifier.fillMaxWidth().height(PrimaryButtonHeight)) { GoogleMark(); Spacer(Modifier.width(12.dp)); Text(if (oauthLaunching) "Opening sign-in…" else if (oauthPending) "Resume sign-in" else it.displayName ?: "Continue with Google", fontWeight = FontWeight.SemiBold) }
                Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) { HorizontalDivider(Modifier.weight(1f), color = Color.White.copy(.1f)); Text("or", color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(horizontal = 12.dp)); HorizontalDivider(Modifier.weight(1f), color = Color.White.copy(.1f)) }
            }
            Column(Modifier.bringIntoViewRequester(form).onFocusChanged { typing = it.hasFocus }.padding(bottom = 10.dp), verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            TextField(
                value = email,
                onValueChange = { email = it; error = null },
                label = { Text("Email address") }, placeholder = { Text("you@example.com") },
                singleLine = true, shape = RoundedCornerShape(12.dp), colors = conduitFilledFieldColors(),
                modifier = Modifier.fillMaxWidth().semantics { contentType = ContentType.Username + ContentType.EmailAddress },
            )
            if (recovering) TextField(value = recoveryCode, onValueChange = { recoveryCode = it; error = null }, label = { Text("Recovery code") }, placeholder = { Text("XXXX-XXXX-XXXX-XXXX") }, singleLine = true, shape = RoundedCornerShape(12.dp), colors = conduitFilledFieldColors(), modifier = Modifier.fillMaxWidth())
            TextField(
                value = password,
                onValueChange = { password = it; error = null },
                label = { Text(if (recovering) "New password" else "Password") }, placeholder = { Text(if (registering || recovering) "At least 8 characters" else "Enter your password") },
                singleLine = true, shape = RoundedCornerShape(12.dp), colors = conduitFilledFieldColors(),
                visualTransformation = androidx.compose.ui.text.input.PasswordVisualTransformation(),
                modifier = Modifier.fillMaxWidth().semantics { contentType = if (registering || recovering) ContentType.NewPassword else ContentType.Password },
            )
            error?.let { Text(it, color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center) }
            val canSubmit = authenticationReady && !pending && email.isNotBlank() && password.length >= 8 && (!recovering || recoveryCode.isNotBlank())
            Button(
                enabled = canSubmit,
                onClick = {
                    pending = true
                    if (recovering) onRecover(email, recoveryCode, password) else if (registering) onRegister(email, password) else onSignIn(email, password)
                },
                colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.primary, contentColor = Color(0xFF141414), disabledContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh, disabledContentColor = MaterialTheme.colorScheme.onSurface.copy(alpha = .38f)),
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier.fillMaxWidth().padding(top = 4.dp).height(PrimaryButtonHeight),
            ) {
                Text(
                    if (pending) "Please wait…" else if (recovering) "Reset password" else if (registering) "Create account" else "Sign in",
                    fontWeight = FontWeight.SemiBold,
                )
            }
            }
            if (password.isNotEmpty() && password.length < 8) {
                Text(
                    "Password must contain at least 8 characters.",
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            // Pulled up 18dp so the links' text sits about 22dp under the button, despite TextButton's touch padding.
            Column(Modifier.fillMaxWidth().offset(y = (-18).dp), horizontalAlignment = Alignment.CenterHorizontally) {
                // Secondary links share one style: gray lead-in, white action.
                if (authenticationReady && !recovering && !registering) TextButton(onClick = { recovering = true; error = null; password = "" }) { OnboardingLink("Lost your password?", "Use recovery code") }
                if (recovering) TextButton(onClick = { recovering = false; error = null; password = "" }) { OnboardingLink("Remembered it?", "Back to sign in") }
                if (authentication.localRegistration && !recovering) {
                    TextButton(onClick = { registering = !registering; error = null }) {
                        if (registering) OnboardingLink("Already have an account?", "Sign in") else OnboardingLink("New here?", "Create a local account")
                    }
                }
            }
                }
            }
            Spacer(Modifier.weight(2f))
        }
      }
        if (showServerDialog) ConduitDialog(
            "Choose your server",
            onDismiss = { if (!serverPending) showServerDialog = false },
            message = "Your choice stays on this device.",
            confirm = DialogAction(if (serverPending) "Checking…" else "Connect", enabled = !serverPending && (useDefault || customServer.isNotBlank())) { onConnectServer(if (useDefault) DefaultServerEndpoint.baseUrl else customServer) },
            cancel = DialogAction("Cancel", enabled = !serverPending) { showServerDialog = false },
        ) {
            DialogChoice("Default server", useDefault, DefaultServerEndpoint.baseUrl, outlined = true) { useDefault = true }
            Spacer(Modifier.height(8.dp))
            DialogChoice("Self-hosted server", !useDefault, "Connect directly to your own instance", outlined = true) { useDefault = false }
            if (!useDefault) ConduitField(customServer, { customServer = it }, "Server address", Modifier.fillMaxWidth().padding(top = 12.dp), placeholder = "https://conduit.example.com")
            serverError?.let { Text(it, Modifier.padding(top = 8.dp), color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
        }
        SnackbarHost(
            hostState = serverSnackbar,
            modifier = Modifier.align(Alignment.BottomCenter).safeContentPadding().padding(12.dp),
        ) { data -> ConduitSnackbar(data) }
    }
}

@Composable
private fun GoogleMark() {
    Canvas(Modifier.size(19.dp)) {
        val stroke = size.minDimension * .19f
        val inset = stroke / 2f
        val arcSize = androidx.compose.ui.geometry.Size(size.width - stroke, size.height - stroke)
        val topLeft = androidx.compose.ui.geometry.Offset(inset, inset)
        val style = Stroke(stroke, cap = StrokeCap.Butt)
        drawArc(Color(0xFF4285F4), -42f, 96f, false, topLeft, arcSize, style = style)
        drawArc(Color(0xFF34A853), 54f, 86f, false, topLeft, arcSize, style = style)
        drawArc(Color(0xFFFBBC05), 140f, 70f, false, topLeft, arcSize, style = style)
        drawArc(Color(0xFFEA4335), 210f, 108f, false, topLeft, arcSize, style = style)
        drawLine(
            color = Color(0xFF4285F4),
            start = androidx.compose.ui.geometry.Offset(size.width * .53f, size.height * .51f),
            end = androidx.compose.ui.geometry.Offset(size.width * .92f, size.height * .51f),
            strokeWidth = stroke,
            cap = StrokeCap.Butt,
        )
        drawLine(
            color = Color(0xFF4285F4),
            start = androidx.compose.ui.geometry.Offset(size.width * .82f, size.height * .48f),
            end = androidx.compose.ui.geometry.Offset(size.width * .82f, size.height * .72f),
            strokeWidth = stroke,
            cap = StrokeCap.Butt,
        )
    }
}

@Composable
private fun ConnectionError(message: String, onRetry: () -> Unit, onChangeServer: () -> Unit) {
    LocalTvPresentation.current?.let { it.ConnectionError(message, onRetry, onChangeServer); return }
    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.fillMaxSize().padding(24.dp),
            verticalArrangement = Arrangement.Center,
        ) {
            Text("Server unavailable", style = OnboardingTitleStyle)
            Text(message, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 6.dp, bottom = 20.dp))
            Button(onClick = onRetry, modifier = Modifier.fillMaxWidth().height(PrimaryButtonHeight), shape = RoundedCornerShape(12.dp)) { Text("Retry", fontWeight = FontWeight.SemiBold) }
            ConduitButton(DialogAction("Use another server", onClick = onChangeServer), Modifier.fillMaxWidth().padding(top = 8.dp), minHeight = PrimaryButtonHeight)
        }
    }
}

@Composable
private fun ServerSetup(state: AppState, dispatch: (AppAction) -> Unit) {
    val api = remember { ConduitApi() }
    DisposableEffect(api) { onDispose(api::close) }
    LaunchedEffect(state.pendingEndpoint) {
        val endpoint = state.pendingEndpoint ?: return@LaunchedEffect
        runCatching { api.validate(endpoint.baseUrl) }
            .onSuccess { dispatch(AppAction.ConnectionSucceeded(endpoint)) }
            .onFailure { cause ->
                dispatch(
                    AppAction.ConnectionFailed(
                        cause.message ?: "Unable to connect to this conduit server",
                    ),
                )
            }
    }
    LocalTvPresentation.current?.let { it.ServerSetup(state, dispatch); return }
    Surface(Modifier.fillMaxSize()) {
        BoxWithConstraints(Modifier.fillMaxSize().safeContentPadding().imePadding()) {
            Column(
                Modifier.widthIn(max = 560.dp).fillMaxWidth().verticalScroll(rememberScrollState()).padding(24.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                OnboardingBrand()
                Text("Connect to your server", style = OnboardingTitleStyle)
                Text(
                    "Use HTTPS for hosted or self-hosted instances. HTTP is limited to local development hosts.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                )
                ConduitField(
                    state.setupInput, { dispatch(AppAction.SetupInputChanged(it)) }, "Server URL", Modifier.fillMaxWidth(),
                    placeholder = "https://conduit.example",
                    note = state.setupError,
                    isError = state.setupError != null,
                )
                val checking = state.pendingEndpoint != null
                ConduitButton(
                    DialogAction(if (checking) "Checking server…" else "Continue", enabled = !checking) { dispatch(AppAction.ConnectRequested) },
                    Modifier.fillMaxWidth(), main = true, minHeight = PrimaryButtonHeight,
                )
                Text(
                    "conduit checks server health and authentication capabilities before saving it.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun AppShell(
    state: AppState,
    platform: PlatformInfo,
    account: AccountStatus.SignedIn,
    api: ConduitApi,
    secureStore: SecureStore,
    progressDatabase: ProgressDatabase,
    titlePlayback: TitlePlaybackRepository,
    preferences: DevicePreferences,
    onPreferencesChanged: (DevicePreferences) -> Unit,
    shareText: (String) -> Unit,
    dispatch: (AppAction) -> Unit,
    onSignOutRequested: () -> Unit,
    onProfilesChanged: (String?) -> Unit,
    onRefreshAccount: () -> Unit,
    onAuthenticationRequired: () -> Unit,
) {
    val profiles = account.bootstrap.households.flatMap { it.profiles }
    val activeProfile = profiles.firstOrNull { it.id == state.activeProfileId } ?: profiles.firstOrNull()
    val endpoint = checkNotNull(state.endpoint)
    val accountId = account.bootstrap.user?.email ?: account.session.token
    val profileCacheScope = profileCacheScope(endpoint.baseUrl, accountId)
    val syncRepository = remember(api, secureStore, profileCacheScope) { ProfileSyncRepository(api, secureStore, profileCacheScope) }
    val incrementalProgress = remember(api, progressDatabase) { IncrementalProgressRepository(api, progressDatabase) }
    val progressOutbox = remember(api, secureStore, incrementalProgress) { PlaybackProgressOutbox(api, secureStore, incrementalProgress) }
    val mutationMutex = remember { Mutex() }
    val profileSyncMutex = remember { Mutex() }
    val appScope = rememberCoroutineScope()
    val playbackSession = remember(appScope) { PlaybackSessionController(appScope) }
    DisposableEffect(playbackSession) { onDispose { playbackSession.close(saveProgress = false) } }
    val p2pEnvironment = rememberP2pEnvironment()
    LaunchedEffect(playbackSession.state.request?.p2pRequestId) {
        if (playbackSession.state.request?.p2pRequestId == null) return@LaunchedEffect
        while (kotlinx.coroutines.currentCoroutineContext().isActive) {
            val playback = playbackSession.state.playback
            playbackSession.p2p.update(
                paused = (!playback.loading && !playback.buffering && !playback.playing) ||
                    (!p2pEnvironment.appActive() && !playback.playing),
                allowed = p2pPermitted,
            )
            delay(500)
        }
    }
    val signOut: () -> Unit = {
        playbackSession.close(saveProgress = false)
        appScope.coroutineContext[kotlinx.coroutines.Job]?.cancel()
        onSignOutRequested()
    }
    val downloads = rememberDownloads()
    val onSignOut = confirmSignOut(profileCacheScope, signOut)
    val watchParty = remember(endpoint.baseUrl, account.session.token, activeProfile?.id) {
        activeProfile?.let { WatchPartySessionController(appScope, api, endpoint.baseUrl, account.session.token, it.id, playbackSession) }
    }
    LaunchedEffect(watchParty, WatchPartyLinks.pending) {
        val link = WatchPartyLinks.pending ?: return@LaunchedEffect
        val controller = watchParty ?: return@LaunchedEffect
        controller.inviteLink = link
        controller.sheetOpen = true
        WatchPartyLinks.pending = null
    }
    DisposableEffect(watchParty) { onDispose { watchParty?.close() } }

    LaunchedEffect(activeProfile?.id) {
        val playbackProfileId = playbackSession.state.request?.identity?.profileId
        if (playbackProfileId != null && playbackProfileId != activeProfile?.id) playbackSession.close()
    }
    var profileSync by remember(activeProfile?.id, account.session.token) {
        mutableStateOf(
            // A cached account does not imply offline mode; let the first sync determine connectivity.
            ProfileSyncState(
                snapshot = activeProfile?.let { syncRepository.cached(it.id) },
                refreshing = activeProfile != null,
                lastSyncedAt = activeProfile?.let { syncRepository.lastSyncedAt(it.id) },
            ),
        )
    }
    val titles = rememberTitlePreloader(api, profileSync.snapshot?.addons.orEmpty())
    var queueManagerOpen by remember(activeProfile?.id) { mutableStateOf(false) }
    val maxAge = activeProfile?.ratingLimit?.takeIf { account.bootstrap.canLimitRatings() }
    val ageLimit = remember(syncRepository, downloads, endpoint.baseUrl, account.session.token, activeProfile?.id, maxAge) {
        if (maxAge == null) return@remember null
        AgeLimit(
            maxAge, syncRepository.cachedAgeLimit(activeProfile.id), { syncRepository.saveAgeLimit(activeProfile.id, it) },
            downloaded = downloads?.ratings(profileCacheScope, activeProfile.id).orEmpty(),
            onRated = { downloads?.rated(profileCacheScope, activeProfile.id, it) },
        ) {
            api.certifications(endpoint.baseUrl, account.session.token, it)
        }
    }
    LaunchedEffect(ageLimit, profileSync.lastSyncedAt) { ageLimit?.run { retries++ } }
    suspend fun synchronizeProfileData(profileId: String, fullResync: Boolean = false): ProfileSyncState {
        val progress = try {
            progressOutbox.flush(endpoint.baseUrl, account.session.token, accountId)
            incrementalProgress.synchronizeResult(endpoint.baseUrl, account.session.token, accountId, profileId, fullResync)
        } catch (cause: Exception) {
            if (cause is CancellationException) throw cause
            ProgressSyncResult(emptyList(), cause)
        }
        return syncRepository.synchronize(endpoint.baseUrl, account.session.token, profileId, progress, fallback = profileSync.snapshot)
    }
    suspend fun synchronizeProfileDataSafely(profileId: String, fullResync: Boolean = false): ProfileSyncState {
        return try {
            synchronizeProfileData(profileId, fullResync)
        } catch (cause: Throwable) {
            if (cause is CancellationException) throw cause
            LifecycleDiagnostics.event(
                "profile.sync.failed",
                "type=${cause::class.simpleName ?: "unknown"}",
            )
            profileSyncFailureState(
                snapshot = profileSync.snapshot ?: runCatching { syncRepository.cached(profileId) }.getOrNull(),
                cause = cause,
                lastSyncedAt = syncRepository.lastSyncedAt(profileId),
            )
        }
    }
    val refreshRequests = remember(activeProfile?.id, account.session.token) { RefreshRequests() }
    var refreshFailures by remember(activeProfile?.id) { mutableIntStateOf(0) }
    val requestRefresh: (Boolean) -> Unit = { full -> refreshRequests.request(full) }
    val refreshAccount by rememberUpdatedState(onRefreshAccount)
    LaunchedEffect(refreshRequests) {
        val profile = activeProfile ?: return@LaunchedEffect
        refreshRequests.request()
        while (true) {
            val full = refreshRequests.next()
            profileSync = profileSync.copy(refreshing = true)
            val result = profileSyncMutex.withLock { synchronizeProfileDataSafely(profile.id, full) }
            if (result.issue == SyncIssue.Authentication) {
                onAuthenticationRequired()
                return@LaunchedEffect
            }
            profileSync = result
            refreshFailures = if (result.issue == null) 0 else (refreshFailures + 1).coerceAtMost(5)
            // Collections and Home rows come with the account, and may have changed on another device.
            if (result.issue == null) refreshAccount()
        }
    }
    DisposableEffect(refreshRequests) { onDispose { refreshRequests.close() } }
    LaunchedEffect(activeProfile?.id, state.activeProfileId) {
        if (activeProfile != null && activeProfile.id != state.activeProfileId) {
            dispatch(AppAction.SelectProfile(activeProfile.id))
        }
    }
    var selectedMedia by remember { mutableStateOf<CatalogItem?>(null) }
    var selectedMediaReturnsToOrigin by remember { mutableStateOf(false) }
    var selectedMediaOpenMode by remember { mutableStateOf(MediaOpenMode.Details) }
    var selectedMediaBackRestore by remember { mutableStateOf<(() -> Unit)?>(null) }
    var profileFlowActive by remember { mutableStateOf(false) }
    var selectedVideoId by remember { mutableStateOf<String?>(null) }
    val homeListState = rememberLazyListState()
    val searchListState = rememberLazyListState()
    val discoverGridState = androidx.compose.foundation.lazy.grid.rememberLazyGridState()
    val libraryGridState = androidx.compose.foundation.lazy.grid.rememberLazyGridState()
    val continueWatchingGridState = androidx.compose.foundation.lazy.grid.rememberLazyGridState()
    val settingsListState = rememberLazyListState()
    val homeCache = remember(activeProfile?.id) {
        val id = activeProfile?.id ?: return@remember HomeScreenCache()
        HomeScreenCache(syncRepository.cachedHome(id)) { syncRepository.saveHome(id, it) }
    }
    var browseQuery by remember(activeProfile?.id) { mutableStateOf("") }
    var focusSearchOnOpen by remember(activeProfile?.id) { mutableStateOf(false) }
    var discoverSelection by remember(activeProfile?.id) { mutableStateOf(DiscoverSelection()) }
    val adaptiveNavigation = remember { AdaptiveNavigationState() }
    var profileLaunchRequest by remember { mutableStateOf<ProfileLaunchRequest?>(null) }
    var profileLaunchSequence by remember { mutableIntStateOf(0) }
    val closeSelectedMedia: () -> Unit = {
        selectedMedia = null
        selectedMediaReturnsToOrigin = false
        selectedMediaOpenMode = MediaOpenMode.Details
        selectedMediaBackRestore = null
    }
    val closeSelectedMediaInteractively: () -> Unit = {
        val previousMedia = selectedMedia
        val previousVideoId = selectedVideoId
        val previousReturnsToOrigin = selectedMediaReturnsToOrigin
        val previousOpenMode = selectedMediaOpenMode
        if (previousMedia != null) {
            selectedMediaBackRestore = {
                selectedMedia = previousMedia
                selectedVideoId = previousVideoId
                selectedMediaReturnsToOrigin = previousReturnsToOrigin
                selectedMediaOpenMode = previousOpenMode
            }
        }
        selectedMedia = null
        selectedMediaReturnsToOrigin = false
        selectedMediaOpenMode = MediaOpenMode.Details
    }
    val cancelSelectedMediaInteractiveClose: () -> Unit = {
        selectedMediaBackRestore?.invoke()
        selectedMediaBackRestore = null
    }
    fun openProfile(target: ProfileLaunchTarget, returnToLibrary: Boolean = false) {
        profileLaunchSequence += 1
        profileLaunchRequest = ProfileLaunchRequest(target, profileLaunchSequence, returnToLibrary)
        dispatch(AppAction.Navigate(AppDestination.Profile))
    }
    val refreshProfileData: () -> Unit = { requestRefresh(true) }
    rememberAppRecoveryTriggers(retryDelayMs = 30_000L * (1L shl refreshFailures)) { requestRefresh(false) }
    // Changing pages and starting a new search or catalog bring the bar back.
    LaunchedEffect(state.destination, browseQuery, discoverSelection) { adaptiveNavigation.reset() }
    val selectMedia: (CatalogItem, String?) -> Unit = { item, videoId ->
        selectedMedia = item
        selectedVideoId = videoId
        selectedMediaReturnsToOrigin = false
        selectedMediaOpenMode = MediaOpenMode.Details
    }
    val latestPreferences by rememberUpdatedState(preferences)
    val profileDownloads = remember(downloads, activeProfile?.id, account.session.token, ageLimit) {
        if (downloads == null || activeProfile == null) return@remember null
        ProfileDownloads(
            downloads, profileCacheScope, activeProfile.id, ageLimit, playbackSession, progressOutbox,
            endpoint.baseUrl, account.session.token, accountId,
            snapshot = { profileSync.snapshot },
            preferences = { latestPreferences },
            openScreen = {
                // The list of sources links here too, and its screen covers every page.
                selectedMedia = null
                selectedMediaReturnsToOrigin = false
                selectedMediaOpenMode = MediaOpenMode.Details
                browseQuery = ""
                dispatch(AppAction.Navigate(AppDestination.Downloads))
            },
        )
    }
    CompositionLocalProvider(
        LocalWatchParty provides watchParty, LocalTitlePreloader provides titles,
        LocalAgeLimit provides ageLimit, LocalDownloads provides profileDownloads,
    ) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
        // A rotated phone can be wider than 720dp while still having very little
        // vertical room. Treat only genuinely large windows as the expanded
        // layout so rotated phones keep the bottom bar. Large windows default to the bottom bar; the side rail returns only when
        // opted into via preferences, and small windows always fall back to it.
        val expanded = maxWidth >= 720.dp && maxHeight >= 600.dp && preferences.railOnTablets
        val snackbarHostState = remember { SnackbarHostState() }
        suspend fun mutateProfile(mutation: ProfileMutation): Result<Unit> {
            val profile = activeProfile ?: return Result.failure(IllegalStateException("No active profile"))
            val result = mutationMutex.withLock {
                val before = profileSync.snapshot
                    ?: return@withLock Result.failure(IllegalStateException("Profile is not synchronized"))
                val optimistic = before.applyOptimistically(mutation)
                profileSync = profileSync.copy(snapshot = optimistic, offline = false, error = null)
                syncRepository.save(optimistic)
                runCatching {
                    val progressOperations = mutation.progressOperations()
                    if (progressOperations.isEmpty()) {
                        api.executeMutation(state.endpoint!!.baseUrl, account.session.token, profile.id, mutation)
                    } else {
                        progressOperations.forEach { operation ->
                            incrementalProgress.enqueue(endpoint.baseUrl, accountId, profile.id, operation)
                        }
                    }
                    if (mutation is ProfileMutation.SetQueue) syncRepository.clearPendingQueue(profile.id)
                    profileSyncMutex.withLock {
                        val synchronized = synchronizeProfileData(profile.id)
                        val postMutation = synchronized.snapshot?.let { snapshot ->
                            when (mutation) {
                                is ProfileMutation.SetQueue,
                                is ProfileMutation.SetDismissed,
                                is ProfileMutation.RemoveProgress -> snapshot.applyOptimistically(mutation)
                                else -> snapshot
                            }
                        }
                        if (postMutation != null) syncRepository.save(postMutation)
                        profileSync = synchronized.copy(snapshot = postMutation)
                    }
                }.recoverCatching { cause ->
                    if (mutation is ProfileMutation.SetQueue) {
                        syncRepository.savePendingQueue(profile.id, mutation.items)
                        profileSync = profileSync.copy(
                            snapshot = optimistic,
                            offline = true,
                            error = "Queue will sync when the server is reachable",
                        )
                        syncRepository.save(optimistic)
                    } else {
                        profileSync = profileSync.copy(snapshot = before, error = cause.message)
                        syncRepository.save(before)
                        throw cause
                    }
                }
            }
            result.exceptionOrNull()?.let { snackbarHostState.showSnackbar(it.message ?: "Unable to update this title") }
            if (result.isSuccess && mutation is ProfileMutation.SetLibrary && !mutation.saved) {
                if (snackbarHostState.showSnackbar(
                        message = "Removed from library",
                        actionLabel = "Undo",
                        duration = SnackbarDuration.Short,
                    ) == SnackbarResult.ActionPerformed
                ) {
                    mutateProfile(mutation.copy(saved = true))
                }
            }
            return result
        }
        val onPlaybackProgressChanged: (ProgressSummary) -> Unit = { saved ->
            val current = profileSync.snapshot
            if (current != null) {
                val updated = current.withProgressUpdate(saved)
                profileSync = profileSync.copy(snapshot = updated, offline = false, error = null)
                syncRepository.save(updated)
            }
        }
        val openMedia: (CatalogItem, String?) -> Unit = { item, videoId ->
            selectMedia(item, videoId)
            if (!state.richActionsHintShown) {
                dispatch(AppAction.RichActionsHintShown)
                appScope.launch { snackbarHostState.showSnackbar("Touch and hold a title for more options") }
            }
        }
        fun beginPlaybackIntent(item: CatalogItem, videoId: String?): String? {
            val profileId = activeProfile?.id ?: return videoId
            val current = playbackSession.state.request?.identity?.takeIf {
                it.profileId == profileId && it.mediaType == item.type && it.mediaId == item.id
            }
            val targetVideoId = videoId ?: current?.videoId
                ?: effectiveResumeVideoId(null, profileSync.snapshot?.progress.orEmpty(), item)
                ?: item.id.takeIf { item.type != "series" }
                ?: return null
            playbackSession.beginPlaybackIntent(
                identity = PlaybackIdentity(profileId, item.type, item.id, targetVideoId),
                title = item.name,
                artwork = item.background ?: item.poster,
            )
            return targetVideoId
        }
        // A watch party plays the host's source, so its position means the same for everyone.
        fun playSaved(item: CatalogItem, videoId: String?) =
            watchParty?.party == null && profileDownloads?.playSaved(item, videoId) == true
        val openContinueWatching: (CatalogItem, String?) -> Unit = open@{ item, videoId ->
            if (playSaved(item, videoId)) return@open
            selectedVideoId = beginPlaybackIntent(item, videoId)
            selectedMedia = item
            selectedMediaReturnsToOrigin = true
            selectedMediaOpenMode = MediaOpenMode.AutoResume
            if (!state.richActionsHintShown) {
                dispatch(AppAction.RichActionsHintShown)
                appScope.launch { snackbarHostState.showSnackbar("Touch and hold a title for more options") }
            }
        }
        LaunchedEffect(watchParty?.media?.videoId, watchParty?.party?.id) {
            val media = watchParty?.media ?: return@LaunchedEffect
            if (watchParty.isGuest) {
                if (playbackSession.state.request?.identity?.videoId != media.videoId) {
                    playbackSession.close()
                    openContinueWatching(CatalogItem(id = media.mediaId, type = media.type, name = media.title, poster = media.poster), media.videoId)
                }
            }
        }
        val openLibraryEntry: (CatalogItem, String?) -> Unit = open@{ item, videoId ->
            if (playSaved(item, videoId)) return@open
            selectedVideoId = beginPlaybackIntent(item, videoId)
            selectedMedia = item
            selectedMediaReturnsToOrigin = true
            selectedMediaOpenMode = MediaOpenMode.AutoResume
        }
        val openContinueWatchingDetails: (CatalogItem) -> Unit = { item ->
            selectedMedia = item
            selectedVideoId = null
            selectedMediaReturnsToOrigin = false
            selectedMediaOpenMode = MediaOpenMode.Details
        }
        val openQueuedItem: (PlaybackQueueItem) -> Unit = open@{ queued ->
            val queuedMedia = CatalogItem(
                id = queued.mediaId,
                type = queued.mediaType,
                name = queued.name,
                poster = queued.poster,
                background = queued.titleBackground,
            )
            if (playSaved(queuedMedia, queued.videoId)) return@open
            beginPlaybackIntent(queuedMedia, queued.videoId)
            selectedMedia = queuedMedia
            selectedVideoId = queued.videoId
            selectedMediaReturnsToOrigin = false
            selectedMediaOpenMode = MediaOpenMode.Queue
        }
        SideEffect {
            profileDownloads?.onProgressChanged = onPlaybackProgressChanged
            profileDownloads?.onPlayQueueItem = openQueuedItem
        }
        fun openPlayingDetails() {
            val request = playbackSession.state.request ?: return
            selectMedia(request.mediaItem ?: return, request.identity.videoId)
            selectedMediaBackRestore = null
        }
        val restorePlayer: () -> Unit = {
            // Minimizing, or opening another title, closes the details screen that owns source,
            // episode and next-episode actions. Reopen it under the player so they work.
            if (!playbackSession.hasLiveOwner) openPlayingDetails()
            playbackSession.restore()
        }
        val openBrowse: (MobileBrowseTarget) -> Unit = { target ->
            when (target) {
                is MobileBrowseTarget.Discover -> {
                    browseQuery = ""
                    discoverSelection = target.selection
                    focusSearchOnOpen = false
                }
                is MobileBrowseTarget.Search -> {
                    browseQuery = target.query
                    focusSearchOnOpen = true
                }
            }
            selectedMedia = null
            selectedMediaReturnsToOrigin = false
            dispatch(AppAction.Navigate(AppDestination.Search))
        }
        val openSearch: () -> Unit = {
            browseQuery = ""
            focusSearchOnOpen = true
            selectedMedia = null
            selectedMediaReturnsToOrigin = false
            dispatch(AppAction.Navigate(AppDestination.Search))
        }
        val navigateMain: (AppDestination) -> Unit = { destination ->
            if (destination != AppDestination.Search) browseQuery = ""
            if (destination == AppDestination.Profile) openProfile(ProfileLaunchTarget.Settings)
            else dispatch(AppAction.Navigate(destination))
        }
        LaunchedEffect(state.notice) {
            state.notice?.let {
                snackbarHostState.showSnackbar(it)
                dispatch(AppAction.DismissNotice)
            }
        }
        LaunchedEffect(Unit) {
            QueueToasts.notices.collect { notice ->
                snackbarHostState.showSnackbar(notice)
            }
        }
        val tv = LocalTvPresentation.current
        val initialLoading = activeProfile != null && selectedMedia == null &&
            playbackSession.state.presentation == PlaybackPresentation.Closed &&
            (if (profileSync.snapshot == null) {
                profileSync.refreshing && profileSync.error == null
            } else {
                // The TV composes only the active page, so home catalogs load only while Home is showing.
                !profileSync.offline && (tv == null || state.destination == AppDestination.Home) &&
                    // Continue Watching comes first, so Home would jump if the other rows did not wait for it.
                    (homeCache.continueWatching.value == null || homeCache.result.value == null && homeCache.catalogError.value == null)
            })
        EpisodeNotificationEffects(preferences.episodeNotifications, ready = !initialLoading, activeProfile, profileSync.snapshot, api) { snapshot, tap ->
            if (playbackSession.state.presentation !in setOf(PlaybackPresentation.Closed, PlaybackPresentation.Mini)) {
                playbackSession.leaveFullScreen(preferences.miniplayerOnBack)
            }
            if (tap.mediaId == null) {
                closeSelectedMedia()
                dispatch(AppAction.Navigate(AppDestination.Calendar))
            } else {
                snapshot.library.firstOrNull { it.type == tap.mediaType && it.id == tap.mediaId }?.let { selectMedia(it.asCatalogItem(), tap.videoId) }
            }
        }
        val playbackAllowsAppChrome = playbackSession.state.presentation in setOf(
            PlaybackPresentation.Closed,
            PlaybackPresentation.Mini,
        )
        val topChromeVisible = !initialLoading && playbackAllowsAppChrome && selectedMedia == null && state.destination in setOf(
            AppDestination.Home,
            AppDestination.Search,
            AppDestination.Library,
        )
        val bottomChromeVisible = !initialLoading && playbackAllowsAppChrome && selectedMedia == null && state.destination in setOf(
            AppDestination.Home,
            AppDestination.Search,
            AppDestination.Library,
            AppDestination.Profile,
            AppDestination.ContinueWatching,
        )
        val glassBackdrop = rememberGlassBackdrop()
        if (tv != null) {
            tv.Shell(
                TvShellModel(
                    state = state,
                    platform = platform,
                    account = account,
                    profiles = profiles,
                    activeProfile = activeProfile,
                    sync = profileSync,
                    api = api,
                    preferences = preferences,
                    onPreferencesChanged = onPreferencesChanged,
                    homeCache = homeCache,
                    notices = snackbarHostState,
                    playbackSession = playbackSession,
                    detailsOpen = selectedMedia != null,
                    details = {
                        selectedMedia?.let { media ->
                            key(MediaDetailsInstanceKey(media.type, media.id, selectedVideoId, selectedMediaOpenMode)) {
                                AgeGate(media, playbackSession, closeSelectedMedia) { MediaDetailsScreen(
                                    item = media,
                                    initialVideoId = selectedVideoId,
                                    returnToHomeOnStreamBack = selectedMediaReturnsToOrigin,
                                    openMode = selectedMediaOpenMode,
                                    addons = profileSync.snapshot?.addons.orEmpty(),
                                    api = api,
                                    progressOutbox = progressOutbox,
                                    profile = activeProfile,
                                    snapshot = profileSync.snapshot,
                                    baseUrl = endpoint.baseUrl,
                                    token = account.session.token,
                                    accountId = accountId,
                                    preferences = preferences,
                                    onPreferencesChanged = onPreferencesChanged,
                                    onProgressChanged = onPlaybackProgressChanged,
                                    onMutation = ::mutateProfile,
                                    onBrowse = openBrowse,
                                    onPlayQueueItem = openQueuedItem,
                                    onReturnToPlayer = restorePlayer,
                                    onBack = closeSelectedMedia,
                                    playbackSession = playbackSession,
                                ) }
                            }
                        }
                    },
                    browseQuery = browseQuery,
                    onBrowseQueryChange = { browseQuery = it },
                    discoverSelection = discoverSelection,
                    onDiscoverSelectionChange = { discoverSelection = it },
                    onOpenMedia = selectMedia,
                    onResume = openLibraryEntry,
                    onOpenResumeDetails = openContinueWatchingDetails,
                    onPlayQueued = openQueuedItem,
                    onMutation = ::mutateProfile,
                    onRefresh = refreshProfileData,
                    dispatch = dispatch,
                    onSignOut = onSignOut,
                    onProfilesChanged = onProfilesChanged,
                    shareText = shareText,
                    onWatchParty = watchParty?.let { party -> { party.sheetOpen = true } },
                    overlayOpen = watchParty?.sheetOpen == true,
                ),
            )
        } else Scaffold(
            snackbarHost = {
                SnackbarHost(snackbarHostState) { data -> ConduitSnackbar(data) }
            },
            contentWindowInsets = WindowInsets(0, 0, 0, 0),
        ) { padding ->
            // Keep one tree for both layouts so crossing the rail breakpoint (for
            // example entering iPad Split View) only toggles the rail instead of
            // remounting the active screen and replaying its original playback intent.
            Row(Modifier.fillMaxSize().padding(padding)) {
                if (expanded && selectedMedia == null) {
                    NavigationRail {
                        Spacer(Modifier.height(16.dp))
                        AppDestination.entries.filter(AppDestination::showInNavigation).forEach { destination ->
                            val railSelected = state.destination == destination ||
                                (state.destination in setOf(AppDestination.Calendar, AppDestination.Downloads) && destination == AppDestination.Library)
                            NavigationRailItem(
                                selected = railSelected,
                                onClick = { navigateMain(destination) },
                                icon = { Icon(destination.icon(railSelected), destination.label) },
                                label = { Text(destination.label) },
                            )
                        }
                    }
                }
                Box(Modifier.weight(1f).then(if (topChromeVisible) Modifier.glassBackdrop(glassBackdrop) else Modifier)) {
                    CompositionLocalProvider(
                        LocalPlatformBackEnabled provides (playbackSession.state.presentation != PlaybackPresentation.FullScreen),
                    ) {
                        AddToCollectionHost(
                            activeProfile?.collections,
                            onSave = { collection ->
                                val saved = api.saveCollection(endpoint.baseUrl, account.session.token, activeProfile!!.id, collection)
                                onProfilesChanged(null)
                                saved.collections.orEmpty()
                            },
                        ) {
                            DestinationContent(
                                state, platform, account, activeProfile, profileSync, api, selectedMedia,
                                selectedVideoId, selectedMediaReturnsToOrigin, selectedMediaOpenMode,
                                openMedia, openLibraryEntry, openContinueWatching, openContinueWatchingDetails, openQueuedItem, restorePlayer,
                                closeSelectedMedia, closeSelectedMediaInteractively, cancelSelectedMediaInteractiveClose, dispatch, onSignOut, onProfilesChanged,
                                // Called for every settings page that opens, so each one starts with the bar showing.
                                { profileFlowActive = it; adaptiveNavigation.reset() },
                                refreshProfileData,
                                progressOutbox,
                                onPlaybackProgressChanged,
                                ::mutateProfile,
                                browseQuery, { browseQuery = it }, discoverSelection, { discoverSelection = it }, openBrowse,
                                { openProfile(ProfileLaunchTarget.History, returnToLibrary = true) },
                                preferences, onPreferencesChanged, shareText, homeListState, searchListState, discoverGridState, libraryGridState, continueWatchingGridState, settingsListState,
                                homeCache,
                                profileLaunchRequest,
                                playbackSession,
                                adaptiveNavigation,
                                Modifier.fillMaxSize(),
                            )
                        }
                    }
                    FadingChrome(topChromeVisible, Modifier.align(Alignment.TopCenter)) { StatusBarDim() }
                }
            }
        }
        FadingChrome(tv == null && topChromeVisible, Modifier.align(Alignment.TopCenter)) {
            MainTopBar(
                profiles = profiles,
                activeProfile = activeProfile,
                query = browseQuery,
                onQueryChange = { value ->
                    browseQuery = value
                    if (state.destination != AppDestination.Search) {
                        dispatch(AppAction.Navigate(AppDestination.Search))
                    }
                },
                requestSearchFocus = focusSearchOnOpen,
                onSearchFocusConsumed = { focusSearchOnOpen = false },
                onSelectProfile = { dispatch(AppAction.SelectProfile(it)) },
                onOpenHome = { navigateMain(AppDestination.Home) },
                onAddProfile = { openProfile(ProfileLaunchTarget.Manage) },
                onOpenAddons = { openProfile(ProfileLaunchTarget.Addons) },
                onOpenSettings = { openProfile(ProfileLaunchTarget.Settings) },
                queueSize = profileSync.snapshot?.queue?.size ?: 0,
                onOpenQueue = { queueManagerOpen = true },
                onSignOut = onSignOut,
                backdrop = glassBackdrop,
                modifier = if (expanded) Modifier.padding(start = 80.dp) else Modifier,
            )
        }
        val isIpad = platform.isIpad()
        val isTablet = platform.isTablet
        val imeInsets = WindowInsets.ime
        val imeDensity = LocalDensity.current
        // Derived so the keyboard's animation does not recompose the app on every frame.
        val imeVisible by remember(imeInsets, imeDensity) { derivedStateOf { imeInsets.getBottom(imeDensity) > 0 } }
        // Compose's iOS inset can stay above zero after the keyboard closes on iPad, so iOS uses UIKit's own report.
        val keyboardVisible = if (platform.name.isIosPlatformName()) PlatformKeyboard.visible else imeVisible
        val appBottomNavigationVisible = !initialLoading && !expanded && bottomChromeVisible &&
            (!profileFlowActive || state.destination == AppDestination.Profile) &&
            !keyboardVisible
        if (tv == null && !expanded) {
            // Adaptive remains the phone default. On iPad it resolves to the
            // full-width native tab bar unless the user explicitly chooses the
            // expanded floating treatment.
            val ipadUsesClassicBar = isIpad && preferences.navigationStyle != NavigationStyle.Expanded
            val classic = ipadUsesClassicBar || preferences.navigationStyle == NavigationStyle.Classic
            val compact = !isIpad && (preferences.navigationStyle == NavigationStyle.Compact ||
                (preferences.navigationStyle == NavigationStyle.Adaptive && adaptiveNavigation.scrolledDown))
            val destinations = AppDestination.entries.filter(AppDestination::showInNavigation)
            // Keep the originating tab highlighted on contextual screens such as
            // watch history: Library when opened from the library header,
            // otherwise the default Home fallback.
            val fromLibraryHistory = state.destination == AppDestination.Profile &&
                profileFlowActive &&
                profileLaunchRequest?.let {
                    it.target == ProfileLaunchTarget.History && it.returnToLibrary
                } == true
            PlatformBottomNavigation(
                destinations = destinations,
                selected = if (fromLibraryHistory) {
                    AppDestination.Library
                } else {
                    state.destination.takeIf { it.showInNavigation } ?: AppDestination.Home
                },
                compact = compact,
                classic = classic,
                adaptive = !isIpad && preferences.navigationStyle == NavigationStyle.Adaptive,
                adaptiveHidden = !isIpad && preferences.navigationStyle == NavigationStyle.Adaptive && adaptiveNavigation.scrolledDown,
                visible = appBottomNavigationVisible,
                onSelect = navigateMain,
                modifier = Modifier.align(Alignment.BottomCenter),
            )
        }
        PlaybackSessionHost(
            controller = playbackSession,
            preferences = preferences,
            onPreferencesChanged = onPreferencesChanged,
            expanded = expanded,
            isTablet = isTablet,
            isIpad = isIpad,
            bottomNavigationVisible = appBottomNavigationVisible,
            snapshot = profileSync.snapshot,
            onMutation = ::mutateProfile,
            skipSegmentsRepository = remember { SkipSegmentsRepository() },
            titlePlayback = titlePlayback,
            onRestore = restorePlayer,
            onShowDetails = {
                openPlayingDetails()
                playbackSession.minimize(notifyOwner = false)
            },
        )
        if (tv == null && queueManagerOpen && playbackSession.state.request == null) {
            PlaybackQueueDrawer(
                items = profileSync.snapshot?.queue.orEmpty(),
                onClose = { queueManagerOpen = false },
                onPlay = { item -> queueManagerOpen = false; openQueuedItem(item) },
                onChange = { items -> mutateProfile(ProfileMutation.SetQueue(items)) },
            )
        }
        profileDownloads?.ResumePrompt()
        watchParty?.let { WatchPartySheet(it, api, account.session.token, inPlayer = playbackSession.state.presentation == PlaybackPresentation.FullScreen) }
        androidx.compose.animation.AnimatedVisibility(
            initialLoading,
            enter = androidx.compose.animation.EnterTransition.None,
            exit = androidx.compose.animation.fadeOut(fadeSpec(ScreenFadeMillis)),
        ) {
            Surface(
                onClick = {},
                modifier = Modifier.fillMaxSize(),
                color = Color.Black,
            ) {
                if (!homeCache.startsWithRows) ConduitLoadingScreen("LOADING YOUR HOME")
            }
        }
    }
}
}

private fun ProfileMutation.progressOperations(): List<ProgressOperation> = when (this) {
    is ProfileMutation.SetDismissed -> listOf(
        if (dismissed) ProgressOperation.DismissTitle(progress.identity())
        else ProgressOperation.RestoreTitle(progress.identity()),
    )
    is ProfileMutation.RemoveProgress -> listOf(ProgressOperation.DeleteEpisode(progress.identity()))
    is ProfileMutation.SetWatched -> {
        val current = progress
        val videoId = current?.videoId ?: video?.id ?: item.id
        val duration = current?.durationMs ?: 0
        listOf(
            ProgressOperation.Upsert(
                identity = ProgressIdentity(item.type, item.id, videoId = videoId, season = video?.season ?: current?.season, episode = video?.episode ?: current?.episode),
                name = item.name,
                poster = item.poster,
                videoTitle = video?.title ?: current?.videoTitle,
                positionMs = if (watched) duration else 0,
                durationMs = duration,
                watched = watched,
                playbackSource = current?.playbackSource,
                checkpointSessionId = "manual:${Clock.System.now()}",
                checkpointSequence = 1,
            ),
        )
    }
    is ProfileMutation.SetSeriesWatched -> videos
        .filter { video -> watched || progress.any { it.videoId == video.id } }
        .map { video ->
            val current = progress.firstOrNull { it.videoId == video.id }
            val duration = current?.durationMs ?: 0
            ProgressOperation.Upsert(
                identity = ProgressIdentity(item.type, item.id, videoId = video.id, season = video.season, episode = video.episode),
                name = item.name,
                poster = item.poster,
                videoTitle = video.title,
                positionMs = if (watched) duration else 0,
                durationMs = duration,
                watched = watched,
                playbackSource = current?.playbackSource,
                checkpointSessionId = "manual:${Clock.System.now()}:${video.id}",
                checkpointSequence = 1,
            )
        }
    is ProfileMutation.SetLibrary,
    is ProfileMutation.SetQueue -> emptyList()
}

private fun ProgressSummary.identity() = ProgressIdentity(
    canonicalTitleId = canonicalTitleId,
    mediaType = mediaType,
    mediaId = mediaId,
    videoId = videoId,
    season = season,
    episode = episode,
)

@Composable
private fun ConduitSnackbar(data: SnackbarData) {
    val removed = data.visuals.message == "Removed from library"
    var dragOffset by remember(data) { mutableFloatStateOf(0f) }
    Surface(
        modifier = Modifier
            .padding(horizontal = 12.dp, vertical = 8.dp)
            .graphicsLayer {
                translationX = dragOffset
                alpha = 1f - (abs(dragOffset) / (size.width.coerceAtLeast(1f) * .9f)).coerceIn(0f, .7f)
            }
            .pointerInput(data) {
                detectHorizontalDragGestures(
                    onHorizontalDrag = { change, amount ->
                        change.consume()
                        dragOffset += amount
                    },
                    onDragEnd = {
                        if (abs(dragOffset) >= size.width * .25f) data.dismiss() else dragOffset = 0f
                    },
                    onDragCancel = { dragOffset = 0f },
                )
            },
        color = Color(0xFF151518),
        contentColor = Color.White,
        shape = RoundedCornerShape(12.dp),
        border = BorderStroke(1.dp, Color.White.copy(alpha = .16f)),
        shadowElevation = 12.dp,
    ) {
        Row(
            Modifier.padding(start = 12.dp, end = 6.dp, top = 8.dp, bottom = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(9.dp),
        ) {
            Icon(
                if (removed) Icons.Rounded.BookmarkRemove else Icons.Rounded.CheckCircle,
                contentDescription = null,
                tint = if (removed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
                modifier = Modifier.size(18.dp),
            )
            Text(data.visuals.message, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
            data.visuals.actionLabel?.let { actionLabel ->
                TextButton(onClick = data::performAction) {
                    Text(actionLabel, color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.Bold)
                }
            }
        }
    }
}

@Composable
private fun DestinationContent(
    state: AppState,
    platform: PlatformInfo,
    account: AccountStatus.SignedIn,
    activeProfile: ProfileSummary?,
    profileSync: ProfileSyncState,
    api: ConduitApi,
    selectedMedia: CatalogItem?,
    selectedVideoId: String?,
    selectedMediaReturnsToOrigin: Boolean,
    selectedMediaOpenMode: MediaOpenMode,
    onSelectMedia: (CatalogItem, String?) -> Unit,
    onSelectLibraryEntry: (CatalogItem, String?) -> Unit,
    onSelectContinueWatching: (CatalogItem, String?) -> Unit,
    onSelectContinueWatchingDetails: (CatalogItem) -> Unit,
    onSelectQueuedItem: (PlaybackQueueItem) -> Unit,
    onReturnToPlayer: () -> Unit,
    onCloseMedia: () -> Unit,
    onInteractiveCloseMedia: () -> Unit,
    onCancelInteractiveCloseMedia: () -> Unit,
    dispatch: (AppAction) -> Unit,
    onSignOut: () -> Unit,
    onProfilesChanged: (String?) -> Unit,
    onProfileFlowChanged: (Boolean) -> Unit,
    onProfileDataChanged: () -> Unit,
    progressOutbox: PlaybackProgressOutbox,
    onPlaybackProgressChanged: (ProgressSummary) -> Unit,
    onProfileMutation: suspend (ProfileMutation) -> Result<Unit>,
    browseQuery: String,
    onBrowseQueryChange: (String) -> Unit,
    discoverSelection: DiscoverSelection,
    onDiscoverSelectionChange: (DiscoverSelection) -> Unit,
    onBrowse: (MobileBrowseTarget) -> Unit,
    onOpenHistoryFromLibrary: () -> Unit,
    preferences: DevicePreferences,
    onPreferencesChanged: (DevicePreferences) -> Unit,
    shareText: (String) -> Unit,
    homeListState: androidx.compose.foundation.lazy.LazyListState,
    searchListState: androidx.compose.foundation.lazy.LazyListState,
    discoverGridState: androidx.compose.foundation.lazy.grid.LazyGridState,
    libraryGridState: androidx.compose.foundation.lazy.grid.LazyGridState,
    continueWatchingGridState: androidx.compose.foundation.lazy.grid.LazyGridState,
    settingsListState: androidx.compose.foundation.lazy.LazyListState,
    homeCache: HomeScreenCache,
    profileLaunchRequest: ProfileLaunchRequest?,
    playbackSession: PlaybackSessionController,
    adaptiveNavigation: AdaptiveNavigationState,
    modifier: Modifier = Modifier,
) {
    LaunchedEffect(state.destination) {
        if (state.destination != AppDestination.Profile) onProfileFlowChanged(false)
        if (state.destination == AppDestination.Home || state.destination == AppDestination.ContinueWatching) {
            onProfileDataChanged()
        }
    }
    val title = selectedMedia?.let { MediaDetailsInstanceKey(it.type, it.id, selectedVideoId, selectedMediaOpenMode) }
    val fade = rememberScreenFade<Any>(title ?: state.destination)
    val background = MaterialTheme.colorScheme.background
    Box(modifier.fillMaxSize().drawBehind { with(fade) { if (last is MediaDetailsInstanceKey) drawGone() } }) {
        AppDestination.entries.forEach { destination ->
            val active = selectedMedia == null && state.destination == destination
            val tabModifier = when {
                // Only the active page moves the bar, so a page left mid-fling cannot hide it again.
                active -> with(fade) { Modifier.zIndex(1f).fillMaxSize().staying(destination, background) }.nestedScroll(adaptiveNavigation)
                // The page being left stays below the new one until that has faded in.
                destination == fade.last -> with(fade) { Modifier.fillMaxSize().clearAndSetSemantics {}.staying(destination, background) }
                else -> Modifier.size(0.dp).clearAndSetSemantics {}
            }
            when (destination) {
                AppDestination.Home -> HomeScreen(
                    profileSync, api, activeProfile?.homeRows.orEmpty(), activeProfile?.collections, onSelectMedia, onSelectContinueWatching, onSelectContinueWatchingDetails, onProfileMutation,
                    onOpenContinueWatching = { dispatch(AppAction.Navigate(AppDestination.ContinueWatching)) },
                    onOpenDiscover = { onBrowse(MobileBrowseTarget.Discover(it)) },
                    onRetrySync = onProfileDataChanged,
                    listState = homeListState, cache = homeCache, modifier = tabModifier, active = active,
                )
                AppDestination.Search -> SearchDiscoverScreen(
                    addons = profileSync.snapshot?.addons.orEmpty(), collections = activeProfile?.collections, api = api,
                    snapshot = profileSync.snapshot, query = browseQuery, onQueryChange = onBrowseQueryChange,
                    selection = discoverSelection, onSelectionChange = onDiscoverSelectionChange,
                    onMutation = onProfileMutation,
                    onSelect = { item, videoId -> onSelectMedia(item, videoId) }, listState = searchListState,
                    gridState = discoverGridState, modifier = tabModifier,
                )
                AppDestination.Library -> MobileLibraryScreen(
                    snapshot = profileSync.snapshot, api = api, onMutation = onProfileMutation,
                    onOpenHistory = onOpenHistoryFromLibrary,
                    onOpenCalendar = { dispatch(AppAction.Navigate(AppDestination.Calendar)) },
                    onSelect = { onSelectMedia(it, null) }, onSelectVideo = onSelectLibraryEntry,
                    gridState = libraryGridState, modifier = tabModifier,
                    syncState = profileSync, onRetry = onProfileDataChanged,
                )
                AppDestination.Calendar -> MobileCalendarScreen(
                    snapshot = profileSync.snapshot,
                    api = api,
                    active = active,
                    onBack = { dispatch(AppAction.Navigate(AppDestination.Library)) },
                    onBackCancelled = { dispatch(AppAction.Navigate(AppDestination.Calendar)) },
                    onSelect = onSelectMedia,
                    modifier = tabModifier,
                )
                AppDestination.Downloads -> DownloadsScreen(
                    active = active,
                    onBack = { dispatch(AppAction.Navigate(AppDestination.Library)) },
                    onBackCancelled = { dispatch(AppAction.Navigate(AppDestination.Downloads)) },
                    onOpenTitle = { onSelectMedia(CatalogItem(it.mediaId, it.mediaType, it.name, poster = it.poster), it.videoId) },
                    modifier = tabModifier,
                )
                AppDestination.Profile -> ProfileSettingsScreen(
                    state, platform, account, activeProfile, profileSync, api, active, dispatch, onSignOut,
                    onProfilesChanged, { if (active) onProfileFlowChanged(it) }, onProfileDataChanged,
                    onProfileMutation, onSelectMedia,
                    preferences, onPreferencesChanged, shareText = shareText,
                    settingsListState = settingsListState,
                    launchRequest = profileLaunchRequest, modifier = tabModifier,
                )
                AppDestination.ContinueWatching -> MobileContinueWatchingScreen(
                    snapshot = profileSync.snapshot, api = api, onMutation = onProfileMutation,
                    active = active,
                    onBack = { dispatch(AppAction.Navigate(AppDestination.Home)) },
                    onBackCancelled = { dispatch(AppAction.Navigate(AppDestination.ContinueWatching)) },
                    onSelect = onSelectContinueWatchingDetails, onSelectVideo = onSelectContinueWatching,
                    gridState = continueWatchingGridState, modifier = tabModifier,
                )
            }
        }
        if (selectedMedia != null) {
            key(title) {
                // The empty pointer input keeps taps from reaching the page below while it is still there.
                Box(with(fade) { Modifier.zIndex(1f).fillMaxSize().pointerInput(Unit) {}.leaving(background) }) {
                    AgeGate(selectedMedia, playbackSession, onCloseMedia) { MediaDetailsScreen(
                        item = selectedMedia,
                        initialVideoId = selectedVideoId,
                        returnToHomeOnStreamBack = selectedMediaReturnsToOrigin,
                        openMode = selectedMediaOpenMode,
                        addons = profileSync.snapshot?.addons.orEmpty(),
                        api = api,
                        progressOutbox = progressOutbox,
                        profile = activeProfile,
                        snapshot = profileSync.snapshot,
                        baseUrl = state.endpoint!!.baseUrl,
                        token = account.session.token,
                        accountId = account.bootstrap.user?.email ?: account.session.token,
                        preferences = preferences,
                        onPreferencesChanged = onPreferencesChanged,
                        onProgressChanged = onPlaybackProgressChanged,
                        onMutation = onProfileMutation,
                        onBrowse = onBrowse,
                        onPlayQueueItem = onSelectQueuedItem,
                        onReturnToPlayer = onReturnToPlayer,
                        onBack = onCloseMedia,
                        onInteractiveBack = onInteractiveCloseMedia,
                        onBackCancelled = onCancelInteractiveCloseMedia,
                        playbackSession = playbackSession,
                    ) }
                }
            }
        }
        // Refresh status uses static text in SyncStatusRow rather than an indeterminate animation.
    }
}

@Composable
private fun BoxScope.PlaybackSessionHost(
    controller: PlaybackSessionController,
    preferences: DevicePreferences,
    onPreferencesChanged: (DevicePreferences) -> Unit,
    expanded: Boolean,
    isTablet: Boolean,
    isIpad: Boolean,
    bottomNavigationVisible: Boolean,
    snapshot: ProfileSnapshot?,
    onMutation: suspend (ProfileMutation) -> Result<Unit>,
    skipSegmentsRepository: SkipSegmentsRepository,
    titlePlayback: TitlePlaybackRepository,
    onRestore: () -> Unit,
    onShowDetails: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val session = controller.state
    val watchParty = LocalWatchParty.current
    val tv = LocalTvPresentation.current
    // A television has no touch surface to restore a mini player from.
    val miniplayerOnBack = preferences.miniplayerOnBack && tv == null
    val engineBridge = remember { PlayerEngineBridge() }
    val request = session.request ?: return
    CloseWhenRefused(request.identity, controller)
    val upNext = playbackUpNext(request, snapshot?.queue.orEmpty())
    SideEffect {
        controller.updateQueuedNext(request.identity, upNext?.queuedItem)
    }
    var skipSegments by remember(request.identity.mediaId, request.season, request.episode) {
        mutableStateOf<List<SkipSegment>>(emptyList())
    }
    LaunchedEffect(request.identity.mediaId, request.season, request.episode) {
        skipSegments = skipSegmentsRepository.forEpisode(
            mediaId = request.identity.mediaId,
            season = request.season,
            episode = request.episode,
        )
    }
    val fullScreen = session.presentation == PlaybackPresentation.FullScreen
    val systemPip = session.presentation == PlaybackPresentation.SystemPip
    val pipHandoffVisible = systemPip && systemPipKeepsAppVisible
    val pipActionReady = isSystemPipActionReady(session.systemPipAvailable, session.playback)
    var controlsVisible by remember(request.identity, request.url) { mutableStateOf(true) }
    var upNextDismissed by remember(request.identity.mediaId, request.identity.videoId) {
        mutableStateOf(false)
    }
    val askStillWatching = shouldAskStillWatching(preferences.askIfStillWatching, controller.autoplayStreak)
    // Dismissing up next, or answering Stop to "Still watching?", skips autoplay for this episode.
    val dismissUpNext = {
        controller.noteViewerInput()
        upNextDismissed = true
    }
    var playerOverlayVisible by remember(request.identity, request.url) { mutableStateOf(false) }
    var temporarySpeedActive by remember(request.identity, request.url) { mutableStateOf(false) }
    var miniOffset by remember(request.identity, request.url) { mutableStateOf(IntOffset.Zero) }
    var miniWidthDp by remember(request.identity, request.url, expanded, isTablet) {
        mutableFloatStateOf(if (expanded || isTablet) 320f else 220f)
    }
    var miniDockedLeft by remember(request.identity, request.url) { mutableStateOf(false) }
    var miniDockedTop by remember(request.identity, request.url) { mutableStateOf(false) }
    var miniGestureActive by remember(request.identity, request.url) { mutableStateOf(false) }
    var playbackHasStarted by remember(session.sessionId, request.identity, request.url) { mutableStateOf(false) }
    var consumedQueueItemKey by remember(session.sessionId) { mutableStateOf<String?>(null) }
    var startupRecoveryRequested by remember(session.sessionId) { mutableStateOf(false) }
    var containerSize by remember { mutableStateOf(IntSize.Zero) }
    var miniSize by remember { mutableStateOf(IntSize.Zero) }
    val playbackSurfaceReady = session.playback.videoWidth > 0 && session.playback.videoHeight > 0
    val density = LocalDensity.current
    val reducedMotion = LocalReducedMotion.current
    val animatedMiniOffset by animateIntOffsetAsState(
        targetValue = miniOffset,
        animationSpec = if (reducedMotion) androidx.compose.animation.core.snap() else spring(dampingRatio = .78f, stiffness = 520f),
        label = "mini-player-corner",
    )

    PlayerOrientationLock(
        active = session.presentation == PlaybackPresentation.FullScreen,
    )
    LaunchedEffect(request.identity, request.url) {
        var lastCheckpoint: Triple<Long, Long, Boolean>? = null
        while (true) {
            kotlinx.coroutines.delay(15_000)
            val playback = controller.state.playback
            val checkpoint = Triple(playback.positionMs, playback.durationMs, playback.ended)
            if (checkpoint != lastCheckpoint) {
                controller.persist()
                lastCheckpoint = checkpoint
            }
        }
    }
    LaunchedEffect(session.playback.ended) {
        if (session.playback.ended) controller.persist()
    }
    LaunchedEffect(
        request.identity.videoId,
        request.url,
        upNext?.queuedItem?.key,
        upNext?.nextEpisodeTitle,
        preferences.autoplayNextEpisode,
        session.playback.ended,
        askStillWatching,
        upNextDismissed,
    ) {
        if (
            preferences.autoplayNextEpisode &&
                upNext != null &&
                session.playback.ended &&
                !askStillWatching &&
                !upNextDismissed
        ) {
            // Autoplay uses the same bounded source-resolution path as an
            // explicit Next action.
            controller.autoplayNext()
        }
    }
    LaunchedEffect(
        session.sessionId,
        request.identity,
        session.playback.playing,
        session.playback.loading,
        session.playback.buffering,
        playbackSurfaceReady,
        snapshot?.queue?.firstOrNull { item ->
            item.mediaId == request.identity.mediaId && item.videoId == request.identity.videoId
        }?.key,
    ) {
        if (
            session.playback.playing &&
                !session.playback.loading &&
                !session.playback.buffering &&
                playbackSurfaceReady
        ) {
            playbackHasStarted = true
        }
        // Queue consumption belongs to the session host because it observes the
        // authoritative request and playback state for every playback entry point.
        if (!session.playback.loading && !session.playback.buffering && playbackSurfaceReady) {
            val queued = snapshot?.queue.orEmpty()
            val consumed = queued.firstOrNull { item ->
                item.mediaId == request.identity.mediaId && item.videoId == request.identity.videoId
            }
            if (consumed != null && consumedQueueItemKey != consumed.key) {
                consumedQueueItemKey = consumed.key
                val remainingQueue = queueAfterPlaybackStarted(
                    queued,
                    request.identity.mediaId,
                    request.identity.videoId,
                )
                onMutation(ProfileMutation.SetQueue(remainingQueue))
            }
        }
        if (!session.playback.playing && session.playback.durationMs > 0) controller.persist()
    }
    LaunchedEffect(session.sessionId, request.url, request.autoRecoveryAttempt, session.playback.engine) {
        if (!request.autoRecoveryAttempt) return@LaunchedEffect
        kotlinx.coroutines.delay(automaticSourceTimeoutMs(preferences.androidPlaybackEngine, session.playback.engine, request.p2pRequestId != null))
        val current = controller.state
        val playback = current.playback
        if (
            current.sessionId == session.sessionId &&
            current.request?.streamKeyForPlayback() == request.streamKeyForPlayback() &&
            savedStreamStartupStalled(request, playback) &&
            !startupRecoveryRequested
        ) {
            startupRecoveryRequested = true
            controller.autoRecoveryFailed(
                session.sessionId,
                "Saved stream failed to start. Choose another stream.",
            )
        }
    }
    LaunchedEffect(session.playback.error) {
        if (
            session.playback.error != null &&
            savedStreamStartupStalled(request, session.playback) &&
            !startupRecoveryRequested
        ) {
            startupRecoveryRequested = true
            controller.autoRecoveryFailed(
                session.sessionId,
                "Saved stream failed to start. Choose another stream.",
            )
        } else if (
            session.playback.error != null &&
            manualSourceSwitchStartupStalled(request, session.playback) &&
            !startupRecoveryRequested
        ) {
            startupRecoveryRequested = true
            controller.manualSourceSwitchFailed(session.sessionId)
        }
    }
    LaunchedEffect(session.notice) {
        if (session.notice != null) {
            kotlinx.coroutines.delay(3_000)
            controller.dismissNotice()
        }
    }

    var interactiveBackRestore by remember { mutableStateOf<(() -> Unit)?>(null) }
    val interactiveBackAvailable = fullScreen &&
        (session.episodePickerOpen || session.streamPicker != null || session.queueOpen)
    fun performNativeBack() {
        val session = controller.state
        when {
            session.queueOpen -> {
                interactiveBackRestore = { controller.openQueue() }
                controller.closeQueue()
            }
            session.streamPicker != null -> {
                val picker = session.streamPicker
                interactiveBackRestore = { controller.showStreamPicker(picker) }
                controller.closeStreamPicker()
            }
            session.episodePickerOpen -> {
                interactiveBackRestore = { controller.openEpisodes() }
                controller.closeEpisodes()
            }
            else -> {
                if (session.transition != null) controller.close()
                else controller.leaveFullScreen(miniplayerOnBack)
            }
        }
    }
    fun cancelNativeBack() {
        interactiveBackRestore?.invoke()
        interactiveBackRestore = null
    }
    PlatformBackHandler(
        // Screens under the player ignore Back, so this is the only handler for it. iOS
        // has no Back over a playing video, but a swipe can still leave the loading cover.
        enabled = fullScreen &&
            (platformBackIncludesFullscreenPlayer || interactiveBackAvailable || session.transition != null),
        // A lambda, because equal function references would keep the first one and its old values.
        onBack = { performNativeBack() },
        onBackCancelled = ::cancelNativeBack,
        interactiveBack = interactiveBackAvailable,
    )
    val initialPlaybackLoad = !playbackHasStarted &&
        (session.playback.loading || session.playback.buffering || !playbackSurfaceReady)
    val playbackTransition = session.transition
    // Until a replacement loads, the request still describes the outgoing
    // title, so its art may only back the cover for the same title.
    val coverRequest = request.takeIf {
        playbackTransition == null || playbackTransition.identity?.mediaId == request.identity.mediaId
    }
    val torrentLoading = (playbackTransition != null || initialPlaybackLoad) && controller.torrentLoading
    val transitionStatus = when {
        playbackTransition != null && session.streamPicker != null && !session.streamPicker.loading -> "Choose a source"
        torrentLoading -> torrentLoadStatus(controller.p2p.status)
        playbackTransition == null -> null
        playbackTransition.loadingSessionId != null -> "Opening video..."
        else -> "Finding source..."
    }
    val presentPlaybackError = session.presentedError != null
    // The opening cover is never left up for good, whatever stopped the load. Failing over
    // to another automatic source keeps the cover up, so it does not restart this limit.
    val loadPending = (playbackTransition != null || initialPlaybackLoad) &&
        session.streamPicker == null && playbackTransition?.awaitingViewer != true && !presentPlaybackError
    LaunchedEffect(playbackTransition?.attemptId, loadPending, torrentLoading) {
        if (!loadPending) return@LaunchedEffect
        kotlinx.coroutines.delay(if (torrentLoading) TorrentLoadTimeoutMs else PlaybackLoadTimeoutMs)
        controller.loadTimedOut(playbackTransition?.attemptId)
    }
    val showPlaybackActions = fullScreen &&
        !pipHandoffVisible &&
        playbackSurfaceReady &&
        playbackTransition == null &&
        !session.playback.loading &&
        !session.playback.buffering &&
        !presentPlaybackError
    val upNextAvailable = fullScreen &&
        upNext != null &&
        playbackTransition == null &&
        shouldShowUpNextBanner(
            positionMs = session.playback.positionMs,
            durationMs = session.playback.durationMs,
            segments = skipSegments,
        )
    val upNextVisible = upNextAvailable && !upNextDismissed
    LaunchedEffect(upNextAvailable, session.sessionId, request.identity.videoId) {
        // Start resolving the next episode while credits roll so tapping Play
        // next (or autoplay at the end) swaps streams without waiting.
        if (upNextAvailable) controller.prefetchUpNext()
    }
    val activeSkip = if (preferences.skipSegments) {
        activeSkipSegment(session.playback.positionMs, skipSegments)
    } else null
    val skipPromptEligible = fullScreen && playbackTransition == null &&
        !initialPlaybackLoad && !presentPlaybackError &&
        !playerOverlayVisible && !session.episodePickerOpen && session.streamPicker == null && !session.queueOpen
    val skipPrompt = rememberSkipPromptState(
        mediaId = request.identity.mediaId,
        videoId = request.identity.videoId,
        segment = activeSkip,
        controlsVisible = controlsVisible,
        eligible = skipPromptEligible,
    )
    val skipPromptVisible = skipPrompt.isVisible(controlsVisible, skipPromptEligible)
    // Read once per load so a pick during playback does not re-run automatic selection.
    val titleChoices = remember(session.sessionId, request.identity) { titlePlayback.load(request.identity) }
    val languages = preferences.languagesFor(titleChoices)
    var subtitleDelayMs by remember(session.sessionId, request.identity) { mutableStateOf(titleChoices.subtitleDelayMs ?: 0L) }

    Box(
        Modifier
            .fillMaxSize()
            .onSizeChanged { containerSize = it }
            .onPreviewKeyEvent { controller.noteViewerInput(); false },
    ) {
        // Adaptive iOS hides the native bar, but the mini-player keeps its
        // corner position so scrolling does not make it jump vertically.
        val miniBottomPadding = if (bottomNavigationVisible) 116.dp else 12.dp
        val renderedMiniOffset = if (miniGestureActive) miniOffset else animatedMiniOffset
        val miniAspectRatio = playbackAspectRatio(
            session.playback.videoWidth,
            session.playback.videoHeight,
        )
        val miniLayout = Modifier
            .align(Alignment.BottomEnd)
            .padding(end = 12.dp, bottom = miniBottomPadding)
            .offset { renderedMiniOffset }
            .width(miniWidthDp.dp)
            .aspectRatio(miniAspectRatio)
        val playerModifier = if (fullScreen || systemPip || tv != null) {
            Modifier.fillMaxSize()
        } else {
            miniLayout.clip(RoundedCornerShape(12.dp))
        }.pointerInput(controller) {
            // Observes touches before the player's own gestures, without consuming them.
            awaitEachGesture {
                awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                controller.noteViewerInput()
            }
        }
        // Keep one native player mounted while a replacement stream resolves.
        // Nuvio follows this lifecycle: the existing surface stays attached and
        // the bridge receives a new URL, avoiding a second UIKit/Metal startup
        // race on the Next path.
        CompositionLocalProvider(LocalPlayerEngineBridge provides engineBridge.takeIf { tv != null }) {
        NativePlayer(
            url = request.url,
            loadId = session.sessionId,
            controlsEnabled = playbackTransition == null,
            transportEnabled = !controller.partyGuest,
            active = playbackTransition == null || playbackTransition.loadingSessionId == session.sessionId,
            presentation = session.presentation,
            command = session.command,
            startPositionMs = request.startPositionMs,
            requestHeaders = request.requestHeaders,
            subtitles = request.subtitles,
            subtitlesResolved = request.subtitlesResolved,
            contentLogo = request.logo,
            contentTitle = request.title,
            contentSubtitle = request.mediaName.takeUnless { it == request.title },
            contentArtwork = request.poster ?: request.artwork,
            hasNextEpisode = upNext != null && !controller.partyGuest,
            onNextEpisode = controller::playNext,
            hasEpisodes = request.hasEpisodes,
            onEpisodes = controller::openEpisodes,
            hasSources = !request.isDownload,
            onSources = controller::openSources,
            touchGestures = preferences.touchGestures && playbackTransition == null && !controller.partyGuest,
            holdToSpeed = preferences.holdToSpeed && playbackTransition == null && !controller.partyGuest,
            preferredAudioLanguage = languages.audio,
            preferredSubtitleLanguage = languages.subtitle,
            secondarySubtitleLanguage = languages.secondarySubtitle,
            onTrackChoice = { titlePlayback.remember(request.identity, it) },
            forcedSubtitlesOnly = languages.forcedSubtitlesOnly,
            subtitleDelayMs = subtitleDelayMs,
            onSubtitleDelayChanged = {
                subtitleDelayMs = it
                titlePlayback.remember(request.identity, TitlePlaybackChoices(subtitleDelayMs = it))
            },
            subtitleStyle = preferences.subtitleStyle,
            onSubtitleStyleChanged = { onPreferencesChanged(preferences.copy(subtitleStyle = it)) },
            androidPlaybackEngine = preferences.androidPlaybackEngine,
            playbackTuning = remember(session.sessionId) {
                PlaybackTuning(preferences.readAheadSeconds, preferences.hardwareDecoding)
            }.copy(mixAudioWithOtherApps = preferences.mixAudioWithOtherApps),
            onControlsVisibilityChanged = { if (tv == null) controlsVisible = it },
            onOverlayVisibilityChanged = { playerOverlayVisible = it },
            onTemporarySpeedChanged = { temporarySpeedActive = it },
            onSystemPipChanged = controller::systemPipChanged,
            onSystemPipAvailabilityChanged = controller::systemPipAvailabilityChanged,
            interactiveResize = miniGestureActive,
            modifier = playerModifier,
            onState = { playback ->
                controller.updatePlayback(
                    session.sessionId,
                    request.streamKeyForPlayback(),
                    playback,
                )
            },
        )
        }

        if (shouldHideInlinePlaybackForPip(systemPip, systemPipKeepsAppVisible)) {
            // The native player must keep decoding for PiP, but its inline
            // surface should not remain visible underneath the PiP window.
            Box(Modifier.matchParentSize().background(Color.Black))
        }

        if (tv != null) {
            tv.PlayerOverlays(
                this,
                TvPlayerModel(
                    controller = controller,
                    session = session,
                    request = request,
                    snapshot = snapshot,
                    onMutation = onMutation,
                    openingTitle = playbackTransition?.title ?: request.mediaName,
                    openingArtwork = playbackTransition?.artwork ?: coverRequest?.artwork,
                    openingLogo = playbackTransition?.logo ?: coverRequest?.logo,
                    openingStatus = transitionStatus,
                    opening = playbackTransition != null || (initialPlaybackLoad && !presentPlaybackError),
                    buffering = playbackTransition == null && session.playback.buffering &&
                        !initialPlaybackLoad && !presentPlaybackError,
                    error = session.presentedError,
                    upNext = upNext.takeIf { upNextVisible },
                    askStillWatching = askStillWatching,
                    onDismissUpNext = dismissUpNext,
                    hasNext = upNext != null && !controller.partyGuest,
                    skip = activeSkip.takeIf { skipPromptVisible },
                    engine = engineBridge,
                    onWatchParty = watchParty?.let { party -> { party.sheetOpen = true } },
                    inWatchParty = watchParty?.party != null,
                    overlayOpen = watchParty?.sheetOpen == true,
                    onControlsVisibilityChanged = { controlsVisible = it },
                    onClose = {
                        if (controller.state.transition != null) controller.close()
                        else controller.leaveFullScreen(miniplayerOnBack)
                    },
                ),
            )
        } else if (fullScreen || pipHandoffVisible) {
            if (playbackTransition != null || (initialPlaybackLoad && !presentPlaybackError)) {
                PlayerOpeningOverlay(
                    artwork = playbackTransition?.artwork ?: coverRequest?.artwork,
                    logo = playbackTransition?.logo ?: coverRequest?.logo,
                    title = playbackTransition?.title ?: request.mediaName,
                    status = transitionStatus,
                    modifier = Modifier.matchParentSize(),
                )
            }
            if (fullScreen && playbackTransition == null && session.playback.buffering && !initialPlaybackLoad && !presentPlaybackError) {
                PlayerBufferingOverlay(Modifier.matchParentSize())
            }
            FadingChrome(
                playbackTransition != null || (controlsVisible && !playerOverlayVisible) || pipHandoffVisible,
                Modifier.align(Alignment.TopStart),
                FadeMillis,
            ) {
                Row(
                    modifier = Modifier
                        .statusBarsPadding()
                        .padding(top = windowedIpadTopInset())
                        .fillMaxWidth()
                        .padding(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (pipHandoffVisible) {
                        IconButton(
                            onClick = controller::close,
                            modifier = Modifier.background(Color.Black.copy(.55f), androidx.compose.foundation.shape.CircleShape),
                        ) { Icon(Icons.Rounded.Close, "Close player", tint = Color.White) }
                    } else {
                        PlayerBackButton {
                            if (playbackTransition != null) controller.close()
                            else controller.leaveFullScreen(preferences.miniplayerOnBack)
                        }
                    }
                    Spacer(Modifier.width(10.dp))
                    Box(Modifier.weight(1f)) {
                        // Stays up while the video buffers, so the title does not change after a seek.
                        val media = request.mediaItem?.takeIf {
                            fullScreen && playbackTransition == null && !initialPlaybackLoad && !presentPlaybackError
                        }
                        if (media != null) {
                            PlayerDetailsButton(
                                title = media.name,
                                episode = playerEpisodeLabel(request),
                                onClick = onShowDetails,
                            )
                        } else {
                            Text(
                                playbackTransition?.title ?: request.title,
                                color = Color.White,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                    if (showPlaybackActions && watchParty != null) {
                        IconButton(onClick = { watchParty.sheetOpen = true }) {
                            Icon(Icons.Rounded.People, "Watch together", tint = Color.White)
                        }
                    }
                    if (showPlaybackActions) {
                        BadgedBox(
                            badge = {
                                val count = snapshot?.queue?.size ?: 0
                                if (count > 0) Badge { Text(count.coerceAtMost(99).toString()) }
                            },
                        ) {
                            IconButton(
                                onClick = controller::openQueue,
                            ) { Icon(Icons.Rounded.QueueMusic, "Queue", tint = Color.White) }
                        }
                    }
                    if (showPlaybackActions && pipActionReady) {
                        IconButton(
                            onClick = { controller.send(PlaybackCommand.EnterSystemPip) },
                        ) { Icon(Icons.Rounded.PictureInPictureAlt, "Picture in Picture", tint = Color.White) }
                    }
                }
            }
            if (pipHandoffVisible) {
                PipHandoffIndicator(Modifier.matchParentSize())
            }
            if (temporarySpeedActive) {
                Text(
                    "» 2×",
                    color = Color.White,
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(top = 12.dp)
                        .background(Color.Black.copy(.72f), RoundedCornerShape(12.dp))
                        .padding(horizontal = 14.dp, vertical = 8.dp),
                )
            }
            session.notice?.let { notice ->
                Surface(
                    modifier = Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 24.dp),
                    color = Color(0xF0202022),
                    shape = RoundedCornerShape(8.dp),
                    border = BorderStroke(1.dp, Color.White.copy(.14f)),
                ) { Text(notice, color = Color.White, modifier = Modifier.padding(horizontal = 16.dp, vertical = 11.dp)) }
            }
            if (fullScreen) session.presentedError?.let { message ->
                Box(Modifier.matchParentSize().background(Color.Black.copy(.58f))) {
                    Surface(
                        modifier = Modifier.align(Alignment.BottomCenter).fillMaxWidth(),
                        color = Color(0xFA08080A),
                        tonalElevation = 0.dp,
                        shadowElevation = 18.dp,
                    ) {
                        Column(
                            Modifier.navigationBarsPadding().padding(horizontal = 22.dp, vertical = 18.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(session.errorTitle, color = Color.White, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
                            Text(message, color = Color.White.copy(.72f), style = MaterialTheme.typography.bodyMedium)
                            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                ConduitButton(DialogAction("Retry", onClick = controller::retry), main = true)
                                if (!request.isDownload) ConduitButton(DialogAction("Choose source", onClick = controller::openSources))
                                val remaining = queueAfterSkip(snapshot?.queue.orEmpty(), session.targetIdentity, session.failedMidPlay)
                                if (remaining != null) {
                                    ConduitButton(DialogAction("Skip item") {
                                        scope.launch {
                                            if (onMutation(ProfileMutation.SetQueue(remaining)).isSuccess) {
                                                remaining.firstOrNull()?.let(controller::playQueueItem) ?: controller.close()
                                            }
                                        }
                                    })
                                }
                                ConduitButton(DialogAction("Close", onClick = controller::close))
                            }
                        }
                    }
                }
            }
            val compactUpNext = with(density) {
                containerSize.width.toDp() < 600.dp || containerSize.height.toDp() < 600.dp
            }
            val overlayBottomPadding = playerActionBottomPaddingDp(
                controlsVisible = controlsVisible,
                compactUpNext = compactUpNext,
                isTablet = isTablet,
            ).dp
            val skipOnRight = isIpad && preferences.skipButtonPosition == SkipButtonPosition.Right
            val skipBottomPadding = overlayBottomPadding + if (skipOnRight && upNextVisible) {
                if (compactUpNext) 84.dp else 96.dp
            } else {
                0.dp
            }
            if (upNextVisible) {
                Surface(
                    Modifier
                        .align(Alignment.BottomEnd)
                        .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.End))
                        .padding(end = 18.dp, bottom = overlayBottomPadding)
                        .widthIn(
                            min = if (compactUpNext) 280.dp else 300.dp,
                            max = if (compactUpNext) 320.dp else 365.dp,
                        ),
                    color = Color(0xE619191B),
                    shape = RoundedCornerShape(if (compactUpNext) 16.dp else 20.dp),
                    border = BorderStroke(1.dp, Color.White.copy(.16f)),
                ) {
                    Box {
                        Row(
                            Modifier.padding(
                                start = if (compactUpNext) 8.dp else 10.dp,
                                top = if (compactUpNext) 8.dp else 10.dp,
                                end = if (compactUpNext) 40.dp else 44.dp,
                                bottom = if (compactUpNext) 8.dp else 10.dp,
                            ),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            AsyncImage(
                                upNext.nextEpisodeArtwork,
                                null,
                                Modifier
                                    .size(
                                        width = if (compactUpNext) 68.dp else 80.dp,
                                        height = if (compactUpNext) 46.dp else 52.dp,
                                    )
                                    .clip(RoundedCornerShape(if (compactUpNext) 9.dp else 11.dp)),
                                contentScale = ContentScale.Crop,
                            )
                            Spacer(Modifier.width(if (compactUpNext) 8.dp else 10.dp))
                            Column(Modifier.weight(1f)) {
                                Text(
                                    listOfNotNull(
                                        when {
                                            askStillWatching -> "STILL WATCHING?"
                                            upNext.nextItemQueued -> "UP NEXT"
                                            else -> "NEXT EPISODE"
                                        },
                                        upNext.episodeLabel,
                                    ).joinToString(" · "),
                                    color = Color.White.copy(.6f),
                                    style = MaterialTheme.typography.labelSmall,
                                )
                                Text(
                                    upNext.nextEpisodeTitle.orEmpty(),
                                    color = Color.White,
                                    fontSize = if (compactUpNext) 14.sp else 15.sp,
                                    lineHeight = if (compactUpNext) 16.sp else 18.sp,
                                    fontWeight = FontWeight.Bold,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            FilledTonalIconButton(
                                onClick = { controller.noteViewerInput(); controller.playNext() },
                                modifier = Modifier.size(36.dp),
                            ) {
                                Icon(Icons.Rounded.PlayArrow, if (askStillWatching) "Keep watching" else "Play next")
                            }
                        }
                        Surface(
                            onClick = dismissUpNext,
                            modifier = Modifier
                                .align(Alignment.TopEnd)
                                .padding(6.dp)
                                .size(28.dp),
                            color = Color.White.copy(.10f),
                            contentColor = Color.White,
                            shape = CircleShape,
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Icon(
                                    Icons.Rounded.Close,
                                    if (askStillWatching) "Stop watching" else "Dismiss next episode",
                                    modifier = Modifier.size(16.dp),
                                )
                            }
                        }
                    }
                }
            }
            if (activeSkip != null && skipPromptVisible) {
                Surface(
                    onClick = { controller.send(PlaybackCommand.SeekTo(activeSkip.endMs)) },
                    modifier = Modifier
                        .align(if (skipOnRight) Alignment.BottomEnd else Alignment.BottomStart)
                        .windowInsetsPadding(
                            WindowInsets.safeDrawing.only(
                                if (skipOnRight) WindowInsetsSides.End else WindowInsetsSides.Start,
                            ),
                        )
                        .padding(
                            start = if (skipOnRight) 0.dp else 18.dp,
                            end = if (skipOnRight) 18.dp else 0.dp,
                            bottom = skipBottomPadding,
                        ),
                    color = Color(0xE619191B),
                    contentColor = Color.White,
                    shape = RoundedCornerShape(if (compactUpNext) 14.dp else 16.dp),
                    border = BorderStroke(1.dp, Color.White.copy(.16f)),
                ) {
                    Box {
                        if (!controlsVisible) {
                            Canvas(Modifier.matchParentSize()) {
                                drawRect(
                                    color = Color.White.copy(.12f),
                                    size = Size(
                                        this.size.width * skipPrompt.progress.value,
                                        this.size.height,
                                    ),
                                )
                            }
                        }
                        Row(
                            Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(
                                Icons.Rounded.FastForward,
                                contentDescription = null,
                                tint = Color.White,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(Modifier.width(8.dp))
                            Text(
                                skipSegmentLabel(activeSkip.type),
                                fontWeight = FontWeight.SemiBold,
                                style = MaterialTheme.typography.labelLarge,
                            )
                        }
                    }
                }
            }
            if (fullScreen && session.episodePickerOpen && request.episodes.isNotEmpty() && request.mediaItem != null) {
                PlayerEpisodeDrawer(
                    videos = request.episodes,
                    current = request.episodes.firstOrNull { it.id == request.identity.videoId },
                    snapshot = snapshot,
                    actionItem = request.mediaItem,
                    onMutation = onMutation,
                    onDismiss = controller::closeEpisodes,
                    onSelect = { controller.selectEpisode(it.id) },
                    onPlayQueuedItem = { queued ->
                        controller.closeEpisodes()
                        controller.playQueueItem(queued)
                    },
                    fullscreen = false,
                )
            }
            if (fullScreen && session.queueOpen) {
                PlaybackQueueDrawer(
                    items = snapshot?.queue.orEmpty(),
                    onClose = controller::closeQueue,
                    onPlay = controller::playQueueItem,
                    onChange = { items -> onMutation(ProfileMutation.SetQueue(items)) },
                )
            }
            if (fullScreen) {
                session.streamPicker?.let { picker ->
                    PlayerStreamDrawer(
                        episode = picker.episode,
                        streams = picker.streams,
                        addonChoices = picker.addonChoices,
                        selectedAddonId = picker.selectedAddonId,
                        resumeFrom = picker.resumeFrom,
                        loading = picker.loading,
                        error = picker.error,
                        onBack = controller::backToEpisodes,
                        onDismiss = controller::closeStreamPicker,
                        onSelectAddon = controller::selectStreamAddon,
                        onRetry = controller::retryStreams,
                        onSelect = controller::selectStream,
                    )
                }
            }
            // Queue notices render inside the player: the scaffold snackbar
            // host sits below this overlay stack during fullscreen playback.
            if (fullScreen) {
                PlayerQueueToast(modifier = Modifier.align(Alignment.TopCenter))
            }
        } else if (!systemPip) {
            val edgePaddingPx = with(density) { 12.dp.roundToPx() }
            val bottomPaddingPx = with(density) { miniBottomPadding.roundToPx() }
            val topPaddingPx = WindowInsets.statusBars.getTop(density) + edgePaddingPx
            val horizontalLimit = (containerSize.width - miniSize.width - edgePaddingPx * 2).coerceAtLeast(0)
            val verticalLimit = (
                containerSize.height - miniSize.height - bottomPaddingPx - topPaddingPx
            ).coerceAtLeast(0)
            val minimumWidthDp = if (expanded || isTablet) 240f else 180f
            val availableWidthDp = with(density) {
                (containerSize.width - 24.dp.roundToPx()).coerceAtLeast(1).toDp().value
            }
            val maximumWidthDp = (if (isTablet) {
                (availableWidthDp * .60f).coerceAtMost(720f)
            } else if (expanded) {
                480f
            } else {
                340f
            }).coerceAtMost(availableWidthDp).coerceAtLeast(minimumWidthDp)
            val currentHorizontalLimit by rememberUpdatedState(horizontalLimit)
            val currentVerticalLimit by rememberUpdatedState(verticalLimit)
            val currentMinimumWidthDp by rememberUpdatedState(minimumWidthDp)
            val currentMaximumWidthDp by rememberUpdatedState(maximumWidthDp)
            val minimumFlingSpeedPx = with(density) { 50.dp.toPx() }
            val currentMinimumFlingSpeedPx by rememberUpdatedState(minimumFlingSpeedPx)
            LaunchedEffect(horizontalLimit, verticalLimit, miniGestureActive) {
                miniOffset = if (miniGestureActive) {
                    IntOffset(
                        miniOffset.x.coerceIn(-horizontalLimit, 0),
                        miniOffset.y.coerceIn(-verticalLimit, 0),
                    )
                } else {
                    IntOffset(
                        x = if (miniDockedLeft) -horizontalLimit else 0,
                        y = if (miniDockedTop) -verticalLimit else 0,
                    )
                }
            }
            Box(
                miniLayout
                    .clip(RoundedCornerShape(12.dp))
                    .onSizeChanged { miniSize = it }
                    .pointerInput(request.identity, containerSize) {
                        awaitEachGesture {
                            val down = awaitFirstDown(requireUnconsumed = false)
                            val velocityTracker = VelocityTracker()
                            var trackedDrag = Offset.Zero
                            var resizedDuringGesture = false
                            velocityTracker.addPosition(down.uptimeMillis, trackedDrag)
                            miniGestureActive = true
                            do {
                                val event = awaitPointerEvent()
                                val pan = event.calculatePan()
                                val zoom = event.calculateZoom()
                                if (event.changes.count { it.pressed } > 1) {
                                    resizedDuringGesture = true
                                }
                                miniWidthDp = (miniWidthDp * zoom).coerceIn(
                                    currentMinimumWidthDp,
                                    currentMaximumWidthDp,
                                )
                                miniOffset = IntOffset(
                                    x = (miniOffset.x + pan.x.roundToInt())
                                        .coerceIn(-currentHorizontalLimit, 0),
                                    y = (miniOffset.y + pan.y.roundToInt())
                                        .coerceIn(-currentVerticalLimit, 0),
                                )
                                trackedDrag += pan
                                val eventTime = event.changes.maxOfOrNull { it.uptimeMillis }
                                    ?: down.uptimeMillis
                                velocityTracker.addPosition(eventTime, trackedDrag)
                                event.changes.forEach { change ->
                                    if (change.positionChanged()) change.consume()
                                }
                            } while (event.changes.any { it.pressed })
                            val velocity = velocityTracker.calculateVelocity()
                            val speed = sqrt(velocity.x * velocity.x + velocity.y * velocity.y)
                            if (!resizedDuringGesture && speed >= currentMinimumFlingSpeedPx) {
                                val projectedX = miniOffset.x + velocity.x * .25f
                                val projectedY = miniOffset.y + velocity.y * .25f
                                val horizontalDominant = abs(velocity.x) > abs(velocity.y) * 1.35f
                                val verticalDominant = abs(velocity.y) > abs(velocity.x) * 1.35f
                                if (!verticalDominant) {
                                    miniDockedLeft = projectedX < -currentHorizontalLimit / 2f
                                }
                                if (!horizontalDominant) {
                                    miniDockedTop = projectedY < -currentVerticalLimit / 2f
                                }
                            }
                            miniGestureActive = false
                            miniOffset = IntOffset(
                                x = if (miniDockedLeft) -currentHorizontalLimit else 0,
                                y = if (miniDockedTop) -currentVerticalLimit else 0,
                            )
                        }
                    }
                    .clickable(onClick = onRestore),
            ) {
                IconButton(
                    onClick = {
                        controller.send(
                            if (session.playback.playing) PlaybackCommand.Pause else PlaybackCommand.Play,
                        )
                    },
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .padding(2.dp)
                        .background(Color.Black.copy(alpha = .68f), androidx.compose.foundation.shape.CircleShape),
                ) {
                    Icon(
                        if (session.playback.playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                        if (session.playback.playing) "Pause" else "Play",
                        tint = Color.White,
                    )
                }
                IconButton(
                    onClick = controller::close,
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(2.dp)
                        .background(Color.Black.copy(alpha = .68f), androidx.compose.foundation.shape.CircleShape),
                ) {
                    Icon(Icons.Rounded.Close, "Close player", tint = Color.White)
                }
                LinearProgressIndicator(
                    progress = {
                        if (session.playback.durationMs > 0) {
                            (session.playback.positionMs.toFloat() / session.playback.durationMs.toFloat())
                                .coerceIn(0f, 1f)
                        } else {
                            0f
                        }
                    },
                    modifier = Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(3.dp),
                    color = MaterialTheme.colorScheme.primary,
                    trackColor = Color.White.copy(alpha = .28f),
                    gapSize = 0.dp,
                    drawStopIndicator = {},
                )
            }
        }
    }
}

@Composable
private fun BoxScope.PlaybackQueueDrawer(
    items: List<PlaybackQueueItem>,
    onClose: () -> Unit,
    onPlay: (PlaybackQueueItem) -> Unit,
    onChange: suspend (List<PlaybackQueueItem>) -> Result<Unit>,
) {
    val scope = rememberCoroutineScope()
    var confirmClear by remember { mutableStateOf(false) }

    Box(Modifier.matchParentSize().background(Color.Black.copy(.32f))) {
        Box(Modifier.matchParentSize().clickable(onClick = onClose))
        Surface(
            modifier = Modifier.align(Alignment.CenterEnd).fillMaxHeight().fillMaxWidth(.68f),
            color = Color(0xF21A1A1D),
            shape = RoundedCornerShape(topStart = 28.dp, bottomStart = 28.dp),
            shadowElevation = 20.dp,
        ) {
            Column(Modifier.statusBarsPadding().navigationBarsPadding().padding(18.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Queue", color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                    if (items.isNotEmpty()) {
                        Text("  ·  ${items.size}", color = Color.White.copy(.55f), style = MaterialTheme.typography.titleMedium)
                    }
                    Spacer(Modifier.weight(1f))
                    if (items.isNotEmpty()) {
                        TextButton(onClick = { confirmClear = true }) { Text("Clear") }
                    }
                    IconButton(onClick = onClose) { Icon(Icons.Rounded.Close, "Close queue", tint = Color.White) }
                }
                if (items.isEmpty()) {
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Icon(Icons.Rounded.QueueMusic, null, tint = Color.White.copy(.45f), modifier = Modifier.size(34.dp))
                            Text("Your queue is empty", color = Color.White, fontWeight = FontWeight.SemiBold)
                            Text("Add movies or episodes from their menus.", color = Color.White.copy(.58f), style = MaterialTheme.typography.bodySmall)
                        }
                    }
                } else {
                    QueueList(
                        items = items,
                        compact = false,
                        modifier = Modifier.fillMaxWidth().weight(1f),
                        contentPadding = PaddingValues(top = 10.dp),
                        onPlay = onPlay,
                        onCommit = { changed -> onChange(changed) },
                    )
                }
            }
        }
    }
    ClearQueueDialog(
        visible = confirmClear,
        onConfirm = {
            confirmClear = false
            QueueToasts.emit("Queue cleared")
            scope.launch { onChange(emptyList()) }
        },
        onDismiss = { confirmClear = false },
    )
}

/**
 * Queue feedback pill for fullscreen playback. Collected from the shared bus
 * here because the scaffold snackbar renders underneath the player overlay.
 */
@Composable
private fun BoxScope.PlayerQueueToast(modifier: Modifier = Modifier) {
    var message by remember { mutableStateOf("") }
    var visible by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        QueueToasts.notices.collect { notice ->
            message = notice
            visible = true
        }
    }
    LaunchedEffect(visible) {
        if (visible) {
            kotlinx.coroutines.delay(2_200)
            visible = false
        }
    }
    androidx.compose.animation.AnimatedVisibility(
        visible = visible,
        enter = androidx.compose.animation.fadeIn() + androidx.compose.animation.slideInVertically { -it },
        exit = androidx.compose.animation.fadeOut(),
        modifier = modifier
            .statusBarsPadding()
            .padding(top = 64.dp),
    ) {
        Surface(
            color = Color.Black.copy(alpha = .82f),
            contentColor = Color.White,
            shape = RoundedCornerShape(12.dp),
            border = BorderStroke(1.dp, Color.White.copy(alpha = .14f)),
        ) {
            Text(
                message,
                style = MaterialTheme.typography.labelLarge,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            )
        }
    }
}

@Composable
private fun PlayerDetailsButton(title: String, episode: String?, onClick: () -> Unit) {
    Row(
        modifier = Modifier
            .widthIn(max = 248.dp)
            .heightIn(min = 48.dp)
            .clip(RoundedCornerShape(8.dp))
            .clickable(role = Role.Button, onClickLabel = "Show details", onClick = onClick)
            .padding(start = 4.dp, end = 6.dp, top = 4.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f, fill = false)) {
            Text(
                title,
                color = Color.White,
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (episode != null) {
                Text(
                    episode,
                    color = Color.White.copy(alpha = .76f),
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Icon(Icons.Outlined.Info, null, Modifier.size(18.dp), tint = Color.White)
    }
}

@Composable
private fun PlayerBackButton(onClick: () -> Unit) {
    IconButton(
        onClick = onClick,
        modifier = Modifier
            .size(48.dp)
            .background(Color.Black.copy(.55f), androidx.compose.foundation.shape.CircleShape),
    ) {
        Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back", tint = Color.White)
    }
}

@Composable
private fun PipHandoffIndicator(modifier: Modifier = Modifier) {
    Box(
        modifier = modifier.padding(bottom = 104.dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(18.dp),
        ) {
            Icon(
                Icons.Rounded.PictureInPictureAlt,
                contentDescription = null,
                tint = Color.White.copy(alpha = .48f),
                modifier = Modifier.size(168.dp),
            )
            Text(
                "This video is playing in picture in picture.",
                color = Color.White.copy(alpha = .58f),
                style = MaterialTheme.typography.bodyLarge,
            )
        }
    }
}

/** Keeps the clock and battery readable while posters scroll under them. It fades out behind the header. */
@Composable
private fun StatusBarDim(modifier: Modifier = Modifier) {
    Box(
        modifier.fillMaxWidth()
            .background(Brush.verticalGradient(0f to Color.Black.copy(.72f), .55f to Color.Black.copy(.45f), 1f to Color.Transparent))
            .statusBarsPadding().height(37.dp),
    )
}

/** The header's glass: the logo and profile circles at the ends, and the search pill filling the space between. */
private fun Density.headerGlassPieces(size: Size): List<RoundRect> {
    val button = HeaderButtonSize.toPx()
    val gap = HeaderGap.toPx()
    val radius = CornerRadius(button / 2)
    val buttonTop = (size.height - button) / 2
    return listOf(
        RoundRect(Rect(Offset(0f, buttonTop), Size(button, button)), radius),
        RoundRect(Rect(button + gap, 0f, size.width - button - gap, size.height), radius),
        RoundRect(Rect(Offset(size.width - button, buttonTop), Size(button, button)), radius),
    )
}

private val HeaderButtonSize = 48.dp
private val HeaderGap = 8.dp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MainTopBar(
    profiles: List<ProfileSummary>,
    activeProfile: ProfileSummary?,
    query: String,
    onQueryChange: (String) -> Unit,
    requestSearchFocus: Boolean,
    onSearchFocusConsumed: () -> Unit,
    onSelectProfile: (String) -> Unit,
    onOpenHome: () -> Unit,
    onAddProfile: () -> Unit,
    onOpenAddons: () -> Unit,
    onOpenSettings: () -> Unit,
    queueSize: Int,
    onOpenQueue: () -> Unit,
    onSignOut: () -> Unit,
    backdrop: GlassBackdrop,
    modifier: Modifier = Modifier,
) {
    val watchParty = LocalWatchParty.current
    val searchFocus = remember { FocusRequester() }
    var profileMenuOpen by remember { mutableStateOf(false) }
    var showAllProfiles by remember { mutableStateOf(false) }
    val compactProfiles = remember(profiles, activeProfile?.id) {
        listOfNotNull(activeProfile) + profiles.filter { it.id != activeProfile?.id }.take(3)
    }
    val visibleProfiles = if (showAllProfiles) profiles else compactProfiles
    val hiddenProfiles = (profiles.size - compactProfiles.size).coerceAtLeast(0)
    LaunchedEffect(requestSearchFocus) {
        if (requestSearchFocus) {
            searchFocus.requestFocus()
            onSearchFocusConsumed()
        }
    }
    Row(
        modifier.statusBarsPadding().fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = HeaderTopPadding)
            .frostedGlass(backdrop, Density::headerGlassPieces),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(HeaderGap),
    ) {
            Surface(
                onClick = onOpenHome,
                color = Color.Transparent,
                contentColor = Color.White,
                shape = CircleShape,
                modifier = Modifier.size(HeaderButtonSize),
            ) {
                Box(Modifier.padding(4.dp), contentAlignment = Alignment.Center) {
                    ConduitMark(Modifier.fillMaxSize(), tile = false)
                }
            }
            PillSearchField(
                value = query,
                onValueChange = onQueryChange,
                placeholder = "Search movies and shows",
                shortPlaceholder = "Search",
                containerColor = Color.Transparent,
                quietColor = MaterialTheme.colorScheme.onSurface,
                modifier = Modifier.weight(1f).height(mainTopBarHeight(LocalDensity.current.fontScale)).focusRequester(searchFocus),
            )
            Box {
                Surface(
                    onClick = { profileMenuOpen = true },
                    modifier = Modifier.size(HeaderButtonSize),
                    shape = androidx.compose.foundation.shape.CircleShape,
                    color = Color.Transparent,
                    contentColor = Color.Black,
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        val avatarColor = activeProfile?.avatarColor?.let(::topProfileColor) ?: MaterialTheme.colorScheme.primary
                        Surface(
                            modifier = Modifier.size(34.dp),
                            shape = androidx.compose.foundation.shape.CircleShape,
                            color = avatarColor,
                            contentColor = if (avatarColor.luminance() > .45f) Color.Black else Color.White,
                        ) {
                            if (!activeProfile?.avatarUrl.isNullOrBlank()) {
                                AsyncImage(activeProfile.avatarUrl, activeProfile.name, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                            } else Box(contentAlignment = Alignment.Center) {
                                Text(activeProfile?.name?.take(1)?.uppercase() ?: "P", fontWeight = FontWeight.Bold)
                            }
                        }
                    }
                }
                DropdownMenu(
                    expanded = profileMenuOpen,
                    onDismissRequest = { profileMenuOpen = false },
                    offset = androidx.compose.ui.unit.DpOffset(x = 0.dp, y = 4.dp),
                    modifier = Modifier
                        .width(300.dp)
                        .heightIn(max = 480.dp),
                    shape = RoundedCornerShape(12.dp),
                    // One tonal step above the raised fill, so the menu separates from dark hero art without a border.
                    containerColor = Color(0xFF2E2E33),
                    tonalElevation = 0.dp,
                    shadowElevation = 24.dp,
                ) {
                    visibleProfiles.forEach { profile ->
                        DropdownMenuItem(
                            modifier = Modifier
                                .padding(horizontal = 6.dp)
                                .clip(RoundedCornerShape(12.dp))
                                .background(
                                    Color.Transparent,
                                    RoundedCornerShape(12.dp),
                                ),
                            text = {
                                Column {
                                    Text(profile.name, style = MenuLabelStyle, fontWeight = if (profile.id == activeProfile?.id) FontWeight.SemiBold else FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    if (profile.isKids) Text("Kids profile", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            },
                            leadingIcon = {
                                Surface(
                                    modifier = Modifier.size(24.dp),
                                    shape = androidx.compose.foundation.shape.CircleShape,
                                    color = profile.avatarColor?.let(::topProfileColor) ?: MaterialTheme.colorScheme.primary,
                                ) {
                                    if (!profile.avatarUrl.isNullOrBlank()) {
                                        AsyncImage(profile.avatarUrl, profile.name, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                                    } else Box(contentAlignment = Alignment.Center) { Text(profile.name.take(1).uppercase(), style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.Bold, color = Color.Black) }
                                }
                            },
                            trailingIcon = if (profile.id == activeProfile?.id) {{ Icon(Icons.Rounded.Check, "Active profile", tint = MaterialTheme.colorScheme.primary, modifier = Modifier.offset(x = 8.dp).size(20.dp)) }} else if (profile.lock != null) {{ ProfileLockIcon(size = 16.dp) }} else null,
                            onClick = { profileMenuOpen = false; onSelectProfile(profile.id) },
                        )
                    }
                    if (hiddenProfiles > 0) {
                        DropdownMenuItem(
                            modifier = Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(12.dp)),
                            text = { Text(if (showAllProfiles) "Show fewer profiles" else "Show $hiddenProfiles more") },
                            leadingIcon = { Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) { Icon(Icons.Rounded.KeyboardArrowDown, null, Modifier.size(20.dp)) } },
                            onClick = { showAllProfiles = !showAllProfiles },
                        )
                    }
                    DropdownMenuItem(
                        modifier = Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(12.dp)),
                        text = { Text("Add profile", style = MenuLabelStyle) },
                        leadingIcon = { Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) { Icon(Icons.Outlined.PersonAdd, null, Modifier.size(20.dp)) } },
                        onClick = { profileMenuOpen = false; onAddProfile() },
                    )
                    HorizontalDivider(Modifier.padding(start = 55.dp, end = 6.dp, top = 4.dp, bottom = 4.dp), color = Color.White.copy(.06f))
                    if (watchParty != null) {
                        DropdownMenuItem(
                            modifier = Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(12.dp)),
                            text = { Text("Watch together", style = MenuLabelStyle) },
                            leadingIcon = { Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) { Icon(Icons.Outlined.People, null, Modifier.size(20.dp)) } },
                            onClick = { profileMenuOpen = false; watchParty.sheetOpen = true },
                        )
                    }
                    if (queueSize > 0) {
                        DropdownMenuItem(
                            modifier = Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(12.dp)),
                            text = { Text("Queue", style = MenuLabelStyle) },
                            leadingIcon = { Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) { Icon(Icons.Rounded.QueueMusic, null, Modifier.size(20.dp)) } },
                            trailingIcon = { Text(queueSize.toString(), color = MaterialTheme.colorScheme.onSurfaceVariant) },
                            onClick = { profileMenuOpen = false; onOpenQueue() },
                        )
                    }
                    DropdownMenuItem(
                        modifier = Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(12.dp)),
                        text = { Text("Add-ons", style = MenuLabelStyle) },
                        leadingIcon = { Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) { Icon(Icons.Outlined.Extension, null, Modifier.size(20.dp)) } },
                        onClick = { profileMenuOpen = false; onOpenAddons() },
                    )
                    DropdownMenuItem(
                        modifier = Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(12.dp)),
                        text = { Text("Settings", style = MenuLabelStyle) },
                        leadingIcon = { Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) { Icon(Icons.Outlined.Settings, null, Modifier.size(20.dp)) } },
                        onClick = { profileMenuOpen = false; onOpenSettings() },
                    )
                    // The same hairline that closes the profile list sets the session exit apart.
                    HorizontalDivider(Modifier.padding(start = 55.dp, end = 6.dp, top = 4.dp, bottom = 4.dp), color = Color.White.copy(.06f))
                    DropdownMenuItem(
                        modifier = Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(12.dp)),
                        text = { Text("Sign out", style = MenuLabelStyle) },
                        leadingIcon = { Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) { Icon(Icons.AutoMirrored.Rounded.Logout, null, Modifier.size(20.dp)) } },
                        onClick = { profileMenuOpen = false; onSignOut() },
                    )
                }
            }
    }
}

private fun topProfileColor(hex: String): Color = runCatching {
    Color((0xFF000000L or hex.removePrefix("#").toLong(16)).toInt())
}.getOrDefault(Color(0xFFFBBF24))

/** Filled for the selected tab, outlined otherwise, as in Material 3 navigation. */
private fun AppDestination.icon(selected: Boolean): ImageVector = when (this) {
    AppDestination.Home -> if (selected) Icons.Rounded.Home else Icons.Outlined.Home
    AppDestination.Search -> if (selected) Icons.Rounded.Explore else Icons.Outlined.Explore
    AppDestination.Library -> if (selected) Icons.Rounded.VideoLibrary else Icons.Outlined.VideoLibrary
    AppDestination.Calendar -> if (selected) Icons.Rounded.CalendarMonth else Icons.Outlined.CalendarMonth
    AppDestination.Downloads -> if (selected) Icons.Rounded.Download else Icons.Outlined.Download
    AppDestination.Profile -> if (selected) Icons.Rounded.Settings else Icons.Outlined.Settings
    AppDestination.ContinueWatching -> if (selected) Icons.Rounded.History else Icons.Outlined.History
}

@Composable
internal fun RowScope.MobileNavigationItem(
    destination: AppDestination,
    selected: Boolean,
    onClick: () -> Unit,
    showLabel: Boolean,
    modifier: Modifier = Modifier,
) {
    val color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
    Column(
        modifier.clip(RoundedCornerShape(24.dp))
            .background(if (selected) MaterialTheme.colorScheme.primary.copy(alpha = .12f) else Color.Transparent)
            .selectable(selected = selected, role = androidx.compose.ui.semantics.Role.Tab, onClick = onClick).padding(top = if (showLabel) 8.dp else 10.dp, bottom = if (showLabel) 7.dp else 10.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Icon(destination.icon(selected), if (showLabel) null else destination.label, tint = color, modifier = Modifier.size(24.dp))
        if (showLabel) Text(destination.label, color = color, style = MaterialTheme.typography.labelMedium, fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
    }
}

@Composable
private fun SearchFoundation(modifier: Modifier = Modifier) {
    var query by remember { mutableStateOf("") }
    Column(modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(18.dp)) {
        Text("Search", style = MaterialTheme.typography.headlineMedium)
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = { Text("Movies, series, and episodes") },
            leadingIcon = { Icon(Icons.Rounded.Search, null) },
            singleLine = true,
            shape = MaterialTheme.shapes.extraLarge,
            modifier = Modifier.fillMaxWidth(),
        )
        Text(
            if (query.isBlank()) "Search across every compatible installed add-on."
            else "Catalog search is the next part of this mobile slice.",
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun LibrarySummary(snapshot: ProfileSnapshot?) {
    val library = snapshot?.library.orEmpty()
    val progress = snapshot?.progress.orEmpty()
    if (snapshot == null) {
        EmptyFoundationState("Synchronizing your library", "Connect to load this profile's media state.")
        return
    }
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("${library.size} library items", style = MaterialTheme.typography.titleLarge)
            library.take(10).forEach { Text(it.name) }
            if (library.isEmpty()) Text("Your synchronized library is empty.")
        }
    }
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("${progress.size} history entries", style = MaterialTheme.typography.titleLarge)
            progress.take(10).forEach { Text(it.name) }
        }
    }
}

@Composable
private fun EmptyFoundationState(title: String, detail: String) {
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(title, style = MaterialTheme.typography.titleLarge)
            Text(detail, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun SettingsFoundation(
    state: AppState,
    platform: PlatformInfo,
    account: AccountStatus.SignedIn,
    activeProfile: ProfileSummary?,
    profileSync: ProfileSyncState,
    dispatch: (AppAction) -> Unit,
    onSignOut: () -> Unit,
) {
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Profiles", style = MaterialTheme.typography.titleLarge)
            account.bootstrap.households.forEach { household ->
                Text(household.name, style = MaterialTheme.typography.titleMedium)
                household.profiles.forEach { profile ->
                    FilterChip(
                        selected = profile.id == activeProfile?.id,
                        onClick = { dispatch(AppAction.SelectProfile(profile.id)) },
                        label = { Text(profile.name) },
                    )
                }
            }
            OutlinedButton(onClick = onSignOut) { Text("Sign out") }
            Text("${profileSync.snapshot?.addons?.size ?: 0} synchronized add-ons")
        }
    }
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Server", style = MaterialTheme.typography.titleLarge)
            Text(state.endpoint?.label.orEmpty())
            Text(state.endpoint?.baseUrl.orEmpty(), style = MaterialTheme.typography.bodySmall)
            OutlinedButton(onClick = { dispatch(AppAction.ForgetEndpoint) }) { Text("Change server") }
        }
    }
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Device", style = MaterialTheme.typography.titleLarge)
            Text("${platform.name} ${platform.version}")
            Text(platform.device, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun ArchitectureDemo() {
    val client = remember { EngineClient() }
    var engineState by remember { mutableStateOf<EngineState?>(null) }
    var playback by remember { mutableStateOf(PlaybackState()) }
    var playerOpen by remember { mutableStateOf(false) }
    var requestSequence by remember { mutableStateOf(0L) }
    var activeRequestId by remember { mutableStateOf<String?>(null) }
    val resolved = engineState as? EngineState.Resolved

    DisposableEffect(client) {
        onDispose {
            runCatching { client.dispatch(EngineAction.Close()) }
            client.close()
        }
    }

    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Architecture demo", style = MaterialTheme.typography.titleLarge)
            Text("Deterministic local add-on fixture")
            Button(onClick = {
                val requestId = "fixture-${++requestSequence}"
                activeRequestId = requestId
                engineState = client.dispatch(EngineAction.ResolveStreams(requestId = requestId))
                playerOpen = false
            }) { Text("Resolve catalog item") }
            when (val current = engineState) {
                is EngineState.Resolved -> {
                    Text("${current.addonName} · ${current.streamTitle}")
                    Text(current.requestUrl, style = MaterialTheme.typography.bodySmall)
                    Button(onClick = { playerOpen = true }) { Text("Play legal test stream") }
                }
                is EngineState.Error -> Text("${current.code}: ${current.message}")
                is EngineState.Cancelled -> Text("Resolution cancelled")
                else -> Unit
            }
        }
    }
    if (playerOpen && resolved != null) {
        NativePlayer(
            url = resolved.streamUrl,
            active = true,
            modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f),
            onState = { playback = it },
        )
        Text(
            "Native player · ${playback.positionMs / 1000}s / ${playback.durationMs / 1000}s" +
                " · ${playback.engine.name.lowercase()}" +
                if (playback.playing) " · playing" else " · paused",
        )
        playback.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
        OutlinedButton(onClick = {
            playerOpen = false
            activeRequestId?.let { engineState = client.dispatch(EngineAction.Cancel(requestId = it)) }
        }) { Text("Close player") }
    }
}
