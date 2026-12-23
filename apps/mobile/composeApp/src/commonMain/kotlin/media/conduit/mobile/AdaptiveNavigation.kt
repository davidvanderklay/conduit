package media.conduit.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource

/** Tracks whether the page under it was last scrolled down, so the adaptive bottom bar can get out of the way. */
internal class AdaptiveNavigationState : NestedScrollConnection {
    var scrolledDown by mutableStateOf(false)
        private set

    fun reset() {
        scrolledDown = false
    }

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (consumed.y < 0f) scrolledDown = true
        // A pull the page had no room for also counts, so a list that became too short to scroll can bring the bar back.
        else if (consumed.y > 0f || available.y > 0f) scrolledDown = false
        return Offset.Zero
    }
}
