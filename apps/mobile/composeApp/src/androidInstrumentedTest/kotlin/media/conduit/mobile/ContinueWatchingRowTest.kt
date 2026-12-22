package media.conduit.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollToIndex
import androidx.test.ext.junit.runners.AndroidJUnit4
import media.conduit.mobile.account.ConduitApi
import media.conduit.mobile.account.ProfileSnapshot
import media.conduit.mobile.account.ProfileSyncState
import media.conduit.mobile.account.ProgressSummary
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Continue Watching when the title you just watched reaches Home, which is already showing behind the mini player. */
@RunWith(AndroidJUnit4::class)
class ContinueWatchingRowTest {
    @get:Rule
    val compose = createComposeRule()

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
        compose.onNode(hasScrollToIndexAction() and hasAnyDescendant(hasText("One")) and horizontal).performScrollToIndex(2)
        val before = left("Three")
        watch("New")
        assertEquals(before, left("Three"), .5f)
    }

    private fun showHome() {
        val api = ConduitApi()
        compose.setContent {
            HomeScreen(
                sync = ProfileSyncState(snapshot(titles)),
                api = api,
                homeRows = emptyList(),
                onSelect = { _, _ -> },
                onSelectContinueWatching = { _, _ -> },
                onSelectContinueWatchingDetails = {},
                onMutation = { Result.success(Unit) },
                onOpenContinueWatching = {},
                onOpenDiscover = {},
                onRetrySync = {},
            )
        }
        compose.waitUntil(5_000) { compose.onAllNodes(hasText("One")).fetchSemanticsNodes().isNotEmpty() }
    }

    /** Puts [title] first, as watching it does, and waits until Home has the new order. */
    private fun watch(title: String) {
        titles = listOf(title) + (titles - title)
        // Home builds the row off the UI thread and has no signal for when it is done.
        Thread.sleep(500)
        compose.waitForIdle()
    }

    private fun assertStartsWith(title: String) {
        val first = left(title)
        assertTrue("$title starts at $first, before the row", first >= 0f)
        assertTrue("One is not after $title", left("One") > first)
    }

    private fun left(title: String): Float = compose.onNodeWithText(title).getUnclippedBoundsInRoot().left.value

    private val horizontal = SemanticsMatcher.keyIsDefined(SemanticsProperties.HorizontalScrollAxisRange)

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
