package media.conduit.mobile

import android.view.KeyEvent
import androidx.activity.ComponentActivity
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.test.StandardTestDispatcher
import media.conduit.mobile.account.*
import media.conduit.mobile.foundation.AppDestination
import media.conduit.mobile.foundation.AppState
import media.conduit.mobile.foundation.DevicePreferences
import media.conduit.mobile.foundation.PlatformInfo
import media.conduit.mobile.tv.TvShell
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** D-pad focus after a layer above the TV pages closes. */
@RunWith(AndroidJUnit4::class)
class TvFocusReturnTest {
    // Keeps effects on the main thread. See OfflineExperienceTest.
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>(StandardTestDispatcher())

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private var detailsOpen by mutableStateOf(false)

    // The mode outlives this test on the device, and phone tests need touch.
    @After
    fun restoreTouchMode() = instrumentation.setInTouchMode(true)

    @Test
    fun closingDetailsReturnsToTheCardItWasOpenedFrom() {
        show(AppDestination.Home)
        focusCard("Two")
        compose.runOnIdle { detailsOpen = true }
        waitForFocus(hasTestTag("details"))

        compose.runOnIdle { detailsOpen = false }

        waitForFocus(titled("Two"))
    }

    @Test
    fun closingTheProfilePickerStaysInTheSideMenu() {
        show(AppDestination.Library)
        focusCard("Two")
        press(KeyEvent.KEYCODE_BACK)
        waitForFocus(hasText("Library"))
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        waitForFocus(hasText("Tester"))
        press(KeyEvent.KEYCODE_DPAD_CENTER)
        compose.waitUntil(5_000) { exists(hasText("Who is watching?")) }
        press(KeyEvent.KEYCODE_DPAD_DOWN)
        waitForFocus(hasText("Queue"))

        press(KeyEvent.KEYCODE_BACK)

        compose.waitUntil(5_000) { !exists(hasText("Who is watching?")) }
        compose.waitUntil(5_000) { railEntries.any { exists(isFocused() and hasText(it)) } }
    }

    private fun show(destination: AppDestination) {
        instrumentation.setInTouchMode(false)
        val profile = ProfileSummary("profile", "Tester", false)
        val titles = listOf("One", "Two", "Three")
        val library = titles.map { LibraryItemSummary(it, "movie", it, updatedAt = "2026-01-01T00:00:00Z") }
        val progress = titles.map {
            ProgressSummary(
                videoId = it, mediaType = "movie", mediaId = it, name = it, positionMs = 600_000, durationMs = 6_000_000,
                watched = false, continueWatching = true, updatedAt = "2026-01-01T00:00:00Z",
            )
        }
        val snapshot = ProfileSnapshot("profile", addons = emptyList(), library = library, progress = progress, continueWatching = progress)
        val api = ConduitApi()
        compose.setContent {
            val scope = rememberCoroutineScope()
            val playback = remember { PlaybackSessionController(scope) }
            TvShell(
                TvShellModel(
                    state = AppState(destination = destination, activeProfileId = profile.id),
                    platform = PlatformInfo("Android", "test", "test"),
                    account = AccountStatus.SignedIn(StoredSession("http://127.0.0.1", "test"), BootstrapResponse(emptyList(), AccountUser("test@example.test"))),
                    profiles = listOf(profile),
                    activeProfile = profile,
                    sync = ProfileSyncState(snapshot),
                    api = api,
                    preferences = DevicePreferences(),
                    onPreferencesChanged = {},
                    homeCache = remember { HomeScreenCache() },
                    notices = remember { SnackbarHostState() },
                    playbackSession = playback,
                    detailsOpen = detailsOpen,
                    details = {
                        val focus = remember { FocusRequester() }
                        LaunchedEffect(Unit) { focus.requestFocusWhenReady() }
                        Box(Modifier.fillMaxSize().testTag("details").focusRequester(focus).focusable())
                    },
                    browseQuery = "",
                    onBrowseQueryChange = {},
                    discoverSelection = DiscoverSelection(),
                    onDiscoverSelectionChange = {},
                    onOpenMedia = { _, _ -> },
                    onResume = { _, _ -> },
                    onOpenResumeDetails = {},
                    onPlayQueued = {},
                    onMutation = { Result.success(Unit) },
                    onRefresh = {},
                    dispatch = {},
                    onSignOut = {},
                    onProfilesChanged = {},
                    shareText = {},
                    onWatchParty = null,
                    overlayOpen = false,
                ),
            )
        }
    }

    private fun focusCard(title: String) {
        val card = titled(title) and SemanticsMatcher.keyIsDefined(SemanticsActions.RequestFocus)
        compose.waitUntil(5_000) { exists(card) }
        compose.onNode(card).performSemanticsAction(SemanticsActions.RequestFocus)
        waitForFocus(titled(title))
    }

    private fun press(key: Int) {
        compose.waitForIdle()
        instrumentation.sendKeyDownUpSync(key)
        compose.waitForIdle()
    }

    private fun titled(title: String) = hasText(title) or hasContentDescription(title, substring = true)

    private fun waitForFocus(matcher: SemanticsMatcher) =
        compose.waitUntil("focus on ${matcher.description}", 5_000) { exists(isFocused() and matcher) }

    private fun exists(matcher: SemanticsMatcher) = compose.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty()

    private val railEntries = listOf("Home", "Discover", "Library", "Settings", "Tester")
}
