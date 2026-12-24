package media.conduit.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.WindowInfo
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeRight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import kotlinx.coroutines.test.StandardTestDispatcher
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.ProfileSnapshot
import media.conduit.mobile.account.ProfileSyncState
import media.conduit.mobile.account.ProgressSummary
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Where Continue Watching stands when you come back to Home from the landscape player. */
@RunWith(AndroidJUnit4::class)
class ContinueWatchingRowTest {
    // Keeps effects on the main thread. See OfflineExperienceTest.
    @get:Rule
    val compose = createComposeRule(StandardTestDispatcher())

    private var windowWidth by mutableStateOf(Portrait)
    private var titles by mutableStateOf(listOf("One", "Two", "Three", "Four", "Five", "Six"))

    @Test
    fun rowAtItsStartShowsANewTitle() {
        showHome()
        watch("New")
        assertStartsWith("New")
    }

    @Test
    fun rowAtItsStartShowsATitleThatMovedToTheFront() {
        showHome()
        watch("Three")
        assertStartsWith("Three")
    }

    @Test
    fun scrolledRowKeepsItsPlace() {
        showHome()
        compose.onNode(row).performScrollToIndex(2)
        val before = left("Three")
        watch("New")
        assertEquals(before, left("Three"), .5f)
    }

    @Test
    fun rowNearItsEndKeepsItsPlaceAfterTheLandscapePlayer() {
        showHome()
        scrollToEnd()
        // A little before the end, but further than the landscape row can scroll.
        compose.onNode(row).performSemanticsAction(SemanticsActions.ScrollBy) { it(-60f, 0f) }
        compose.waitForIdle()
        val before = left("Six")
        turnTo(Landscape)
        turnTo(Portrait)
        assertEquals(before, left("Six"), .5f)
    }

    @Test
    fun rowAtItsEndStaysThereWhenItsLastTitleWasPlayed() {
        showHome()
        scrollToEnd()
        val end = left("Six")
        turnTo(Landscape)
        watch("Six")
        turnTo(Portrait)
        assertEquals(end, left("Five"), .5f)
    }

    @Test
    fun rowAtItsEndStaysThereWhenItsFirstVisibleTitleWasPlayed() {
        showHome()
        scrollToEnd()
        val end = left("Six")
        turnTo(Landscape)
        watch("Five")
        turnTo(Portrait)
        assertEquals(end, left("Six"), .5f)
    }

    @Test
    fun rowScrolledInLandscapeDoesNotGoBackToItsOldPlace() {
        showHome()
        scrollToEnd()
        turnTo(Landscape)
        compose.onNode(row).performTouchInput { swipeRight() }
        compose.waitForIdle()
        val shown = titles.first { compose.onAllNodesWithText(it).fetchSemanticsNodes().isNotEmpty() && left(it) >= 0f }
        val before = left(shown)
        turnTo(Portrait)
        assertEquals(before, left(shown), .5f)
    }

    @Test
    fun scrolledRowKeepsItsPlaceWhenAnEarlierTitleIsRemoved() {
        showHome()
        compose.onNode(row).performScrollToIndex(1)
        val before = left("Two")
        show(titles - "One")
        assertEquals(before, left("Two"), .5f)
    }

    private fun scrollToEnd() {
        compose.onNode(row).performScrollToIndex(titles.lastIndex)
        compose.waitForIdle()
    }

    private fun turnTo(width: Dp) {
        windowWidth = width
        compose.waitForIdle()
    }

    private fun showHome() {
        val api = ConduitApi()
        compose.setContent {
            val window = object : WindowInfo {
                override val isWindowFocused = true
                override val containerSize = with(LocalDensity.current) { IntSize(windowWidth.roundToPx(), 800.dp.roundToPx()) }
            }
            CompositionLocalProvider(LocalWindowInfo provides window) { Box(Modifier.width(windowWidth)) { HomeScreen(
                sync = ProfileSyncState(snapshot(titles)),
                api = api,
                homeRows = emptyList(),
                collections = null,
                onSelect = { _, _ -> },
                onSelectContinueWatching = { _, _ -> },
                onSelectContinueWatchingDetails = {},
                onMutation = { Result.success(Unit) },
                onOpenContinueWatching = {},
                onOpenDiscover = {},
                onRetrySync = {},
            ) } }
        }
        compose.waitUntil(5_000) { compose.onAllNodes(hasText("One")).fetchSemanticsNodes().isNotEmpty() }
    }

    /** Puts [title] first, as watching it does. */
    private fun watch(title: String) = show(listOf(title) + (titles - title))

    private fun show(newTitles: List<String>) {
        titles = newTitles
        // Home builds the row off the UI thread and has no signal for when it is done.
        // Its effects only run while the test waits, so this can't be a plain sleep.
        val end = System.nanoTime() + 500_000_000
        compose.waitUntil(5_000) { System.nanoTime() > end }
        compose.waitForIdle()
    }

    private fun assertStartsWith(title: String) {
        val first = left(title)
        assertTrue("$title starts at $first, before the row", first >= 0f)
        assertTrue("One is not after $title", left("One") > first)
    }

    private fun left(title: String): Float = compose.onNodeWithText(title).getUnclippedBoundsInRoot().left.value

    /** Home has no catalogs here, so this is its only row. */
    private val row = hasScrollToIndexAction() and SemanticsMatcher.keyIsDefined(SemanticsProperties.HorizontalScrollAxisRange)

    private fun snapshot(titles: List<String>): ProfileSnapshot {
        val progress = titles.mapIndexed { index, title ->
            ProgressSummary(
                videoId = title, mediaType = "movie", mediaId = title, name = title,
                positionMs = 600_000, durationMs = 6_000_000, watched = false, continueWatching = true,
                updatedAt = "2026-01-01T00:00:${59 - index}Z",
            )
        }
        return ProfileSnapshot("profile", addons = emptyList(), library = emptyList(), progress = progress, continueWatching = progress)
    }
}

// Both fit a phone screen, so touches reach the whole row.
private val Portrait = 320.dp
private val Landscape = 400.dp
