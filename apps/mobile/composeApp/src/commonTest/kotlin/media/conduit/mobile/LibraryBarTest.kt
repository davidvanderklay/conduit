package media.conduit.mobile

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class LibraryBarTest {
    // "All types" and "By last watched" at the default text size, in dp.
    private fun bar(width: Int, type: Int = 104, sort: Int = 153) =
        libraryBarSlots(width, type, sort, tools = 84, gap = 10, toolsGap = 6)

    @Test
    fun sharesOneLineWithTheSortFilterOnTheSecondColumn() {
        val bar = bar(width = 370)
        assertEquals(LibraryBarSlot(0, 116, 0), bar.type)
        assertEquals(LibraryBarSlot(126, 153, 0), bar.sort)
        assertEquals(LibraryBarSlot(286, 84, 0), bar.tools)
    }

    @Test
    fun shrinksTheTypeFilterBeforeMovingTheTools() {
        val bar = bar(width = 358)
        assertEquals(105, bar.type.width)
        assertEquals(0, bar.tools.line)
    }

    @Test
    fun movesTheToolsDownOnANarrowPhone() {
        val bar = bar(width = 328)
        assertEquals(0, bar.sort.line)
        assertEquals(LibraryBarSlot(244, 84, 1), bar.tools)
    }

    @Test
    fun neverOverlapsOrShrinksAControlBelowWhatItNeeds() {
        for (width in 288..1000) for (scale in 10..20) {
            val type = 58 * scale / 10 + 46
            for (sort in listOf(107, 132).map { it * scale / 10 + 46 }) {
                val bar = bar(width, type, sort)
                val slots = listOf(bar.type, bar.sort, bar.tools)
                val case = "width $width, scale $scale, sort $sort: $bar"
                assertTrue(bar.type.width >= type && bar.sort.width >= minOf(sort, width) && bar.tools.width == 84, case)
                assertTrue(slots.all { it.x >= 0 && it.x + it.width <= width }, case)
                slots.zipWithNext { a, b -> assertTrue(b.line > a.line || b.x >= a.x + a.width + 6, case) }
            }
        }
    }
}
