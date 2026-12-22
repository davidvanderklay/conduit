package media.conduit.mobile

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

internal const val TABLET_LAYOUT_MIN_WIDTH_DP = 600

internal fun usesAdaptiveMediaGrid(windowWidthDp: Int): Boolean =
    windowWidthDp >= TABLET_LAYOUT_MIN_WIDTH_DP

internal fun mediaGridColumns(windowWidthDp: Int): GridCells =
    if (usesAdaptiveMediaGrid(windowWidthDp)) GridCells.Adaptive(170.dp) else EqualColumns(3)

/**
 * Like [GridCells.Fixed], but every column gets the same whole-pixel width. Fixed hands leftover
 * pixels to the first columns, which makes 2:3 posters in the last column a pixel shorter.
 */
internal class EqualColumns(private val count: Int) : GridCells {
    override fun Density.calculateCrossAxisCellSizes(availableSize: Int, spacing: Int): List<Int> {
        val cell = ((availableSize - spacing * (count - 1)) / count).coerceAtLeast(0)
        return List(count) { cell }
    }
}

// Match the search field's height so large text never overlaps the page heading.
internal fun mainTopBarHeight(fontScale: Float) = (48f + 20f * (fontScale - 1f).coerceAtLeast(0f)).dp

/** Space between the status bar and the floating header. */
internal val HeaderTopPadding = 6.dp

/**
 * Bottom edge of the floating header, measured from the top of the screen. Pages scroll under the header and
 * status bar, so they add this to their content padding instead of insetting themselves.
 */
@Composable
internal fun headerBottom(): Dp =
    WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + HeaderTopPadding + mainTopBarHeight(LocalDensity.current.fontScale)
