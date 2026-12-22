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

internal data class LibraryBarSlot(val x: Int, val width: Int, val line: Int)

internal data class LibraryBarSlots(val type: LibraryBarSlot, val sort: LibraryBarSlot, val tools: LibraryBarSlot)

/**
 * Places the Library page's controls, given the width each one needs. They share one line when they fit, with the
 * sort filter on the grid's second column. A tight line first shrinks the type filter to its label. After that,
 * what does not fit moves to the next line, so narrow phones and large text never cut a control off.
 */
internal fun libraryBarSlots(width: Int, type: Int, sort: Int, tools: Int, gap: Int, toolsGap: Int): LibraryBarSlots {
    val column = maxOf(type, (width - 2 * gap) / 3)
    val besideOthers = width - gap - sort - toolsGap - tools
    val typeWidth = minOf(if (besideOthers >= type) minOf(column, besideOthers) else column, width)
    val sortWidth = minOf(sort, width)
    val sortWraps = typeWidth + gap + sortWidth > width
    val sortX = if (sortWraps) 0 else typeWidth + gap
    val sortLine = if (sortWraps) 1 else 0
    val toolsWrap = sortX + sortWidth + toolsGap + tools > width
    return LibraryBarSlots(
        type = LibraryBarSlot(0, typeWidth, 0),
        sort = LibraryBarSlot(sortX, sortWidth, sortLine),
        tools = LibraryBarSlot(width - tools, tools, if (toolsWrap) sortLine + 1 else sortLine),
    )
}
