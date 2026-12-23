package media.conduit.mobile

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import kotlin.test.Test
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class AdaptiveNavigationTest {
    private val navigation = AdaptiveNavigationState()

    private fun scroll(consumed: Offset = Offset.Zero, available: Offset = Offset.Zero) {
        navigation.onPostScroll(consumed, available, NestedScrollSource.UserInput)
    }

    @Test
    fun hidesOnScrollDownAndReturnsOnScrollUp() {
        scroll(consumed = Offset(0f, -10f))
        assertTrue(navigation.scrolledDown)
        scroll(consumed = Offset(0f, 10f))
        assertFalse(navigation.scrolledDown)
    }

    @Test
    fun staysOnPagesTooShortToScroll() {
        scroll(available = Offset(0f, -10f))
        assertFalse(navigation.scrolledDown)
    }

    @Test
    fun pullingDownReturnsTheBarWhenTheListBecameTooShortToScroll() {
        scroll(consumed = Offset(0f, -10f))
        scroll(available = Offset(0f, 10f))
        assertFalse(navigation.scrolledDown)
    }

    @Test
    fun ignoresHorizontalRows() {
        scroll(consumed = Offset(0f, -10f))
        scroll(consumed = Offset(30f, 0f))
        assertTrue(navigation.scrolledDown)
    }
}
