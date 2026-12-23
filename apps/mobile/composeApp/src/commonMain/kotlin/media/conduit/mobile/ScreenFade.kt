package media.conduit.mobile

import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import media.conduit.mobile.foundation.LocalReducedMotion
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.TimeMark
import kotlin.time.TimeSource

/** When the system last moved a screen away itself, as the swipe from the left edge does on iOS. */
private var systemMovedScreen: TimeMark? = null

internal fun systemMovesScreen() { systemMovedScreen = TimeSource.Monotonic.markNow() }

/** Fades each new screen in over the [last] one, which stays in place until it is covered. */
@Stable
internal class ScreenFade<T>(screen: T, private var live: GraphicsLayer, private var gone: GraphicsLayer) {
    var current = screen
        private set

    /** The screen being left, or null. */
    var last by mutableStateOf<T?>(null)
        private set
    private var progress by mutableFloatStateOf(1f)

    fun change(screen: T, instantly: Boolean) {
        last = if (instantly) null else current
        progress = if (instantly) 1f else 0f
        current = screen
        live = gone.also { gone = live }
    }

    suspend fun run() {
        if (last == null) return
        animate(0f, 1f, animationSpec = tween(ScreenFadeMillis)) { value, _ -> progress = value }
        last = null
    }

    /** For a screen that stays composed. The caller keeps it laid out while it is [last]. */
    fun Modifier.staying(screen: T, background: Color): Modifier =
        graphicsLayer { alpha = if (screen == current) progress else 1f }.drawBehind { drawRect(background) }

    /** For a screen that is gone once it is left. Its last drawing is kept for [drawGone]. */
    fun Modifier.leaving(background: Color): Modifier = drawWithContent {
        live.record {
            drawRect(background)
            this@drawWithContent.drawContent()
        }
        live.alpha = progress
        drawLayer(live)
    }

    fun DrawScope.drawGone() {
        if (last == null) return
        gone.alpha = 1f
        drawLayer(gone)
    }

    /** Frees what the last screen drew. */
    fun forget(density: Density) {
        if (last == null) gone.record(density, LayoutDirection.Ltr, IntSize(1, 1)) {}
    }
}

@Composable
internal fun <T> rememberScreenFade(screen: T): ScreenFade<T> {
    val live = rememberGraphicsLayer()
    val gone = rememberGraphicsLayer()
    val fade = remember { ScreenFade(screen, live, gone) }
    if (fade.current != screen) {
        val moved = systemMovedScreen?.let { it.elapsedNow() < 250.milliseconds } == true
        fade.change(screen, instantly = moved || LocalReducedMotion.current)
    }
    val density = LocalDensity.current
    LaunchedEffect(screen) {
        fade.run()
        fade.forget(density)
    }
    return fade
}

/** Fades between screens of which only one is composed at a time. Belongs on the root of each. */
@Composable
internal fun Modifier.fadeBetween(fade: ScreenFade<*>): Modifier {
    val background = MaterialTheme.colorScheme.background
    return with(fade) { this@fadeBetween.drawBehind { drawGone() }.leaving(background) }
}
