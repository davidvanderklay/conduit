package media.conduit.mobile

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.BlurEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.TileMode
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.graphics.rememberGraphicsLayer
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import kotlin.math.ceil

/** Tint and hairline of glass that does not blur: the browse filters, and the header where blur is unsupported. */
internal val GlassFill = Color(0xDD202023)
internal val GlassEdge = Color.White.copy(alpha = .12f)

/** Blurred glass hides detail by itself, so it needs less tint and a slightly stronger edge. */
private val FrostedFill = Color(0x80202023)
private val FrostedEdge = Color.White.copy(alpha = .14f)

/** A CSS `blur(18px)`. Compose takes a radius and converts it to this deviation as `radius * .57735 + .5`. */
private val BlurDeviation = 18.dp

/** The blur hides fine detail, so it runs at a quarter of the resolution, which measurably lowers its cost per frame. */
private const val BlurScale = .25f

/** Richer color, like `saturate(1.5)`, and 25% darker so white text keeps a 4.5:1 contrast over a pure white poster. */
private val FrostedColors = ColorFilter.colorMatrix(
    ColorMatrix().apply {
        setToSaturation(1.5f)
        timesAssign(ColorMatrix().apply { setToScale(.75f, .75f, .75f, 1f) })
    },
)

/** Whether this system can blur a layer and keep the blur in step with what scrolls behind it. */
internal expect val frostedGlassSupported: Boolean

/** The drawing that floating glass blurs. [glassBackdrop] fills it in and [frostedGlass] reads it. */
internal class GlassBackdrop(val layer: GraphicsLayer) {
    var position by mutableStateOf(Offset.Zero)
}

@Composable
internal fun rememberGlassBackdrop(): GlassBackdrop {
    val layer = rememberGraphicsLayer()
    return remember(layer) { GlassBackdrop(layer) }
}

/** Draws this content through [backdrop]'s layer, so glass above it can draw the same layer again, blurred. */
internal fun Modifier.glassBackdrop(backdrop: GlassBackdrop): Modifier =
    onGloballyPositioned { backdrop.position = it.positionInRoot() }.drawWithContent {
        backdrop.layer.record { this@drawWithContent.drawContent() }
        drawLayer(backdrop.layer)
    }

/**
 * Draws [pieces] of frosted glass behind this element. Only this element's own bounds are blurred, in one pass
 * shared by every piece. Layers keep a live reference to what they draw, so scrolling updates the blur without
 * redrawing here, and nothing runs while the page is still. Without [frostedGlassSupported] the pieces get the
 * tinted [GlassFill] instead.
 */
@Composable
internal fun Modifier.frostedGlass(backdrop: GlassBackdrop, pieces: Density.(Size) -> List<RoundRect>): Modifier {
    val strip = rememberGraphicsLayer()
    val background = MaterialTheme.colorScheme.background
    val density = LocalDensity.current
    val blur = remember(density) {
        val radius = (with(density) { BlurDeviation.toPx() } * BlurScale - .5f) / .57735f
        if (frostedGlassSupported) BlurEffect(radius, radius, TileMode.Mirror) else null
    }
    var position by remember { mutableStateOf(Offset.Zero) }
    return onGloballyPositioned { position = it.positionInRoot() }.drawWithCache {
        val hairline = 1.dp.toPx()
        val shapes = pieces(size)
        val fill = Path().apply { shapes.forEach { addRoundRect(it) } }
        val edge = Path().apply { shapes.forEach { addRoundRect(it.deflated(hairline / 2)) } }
        strip.renderEffect = blur
        strip.colorFilter = FrostedColors
        onDrawBehind {
            if (blur != null) {
                val offset = backdrop.position - position
                strip.record(size = (size * BlurScale).roundUp()) {
                    drawRect(background)
                    scale(BlurScale, Offset.Zero) { translate(offset.x, offset.y) { drawLayer(backdrop.layer) } }
                }
                clipPath(fill) { scale(1 / BlurScale, Offset.Zero) { drawLayer(strip) } }
            }
            drawPath(fill, if (blur != null) FrostedFill else GlassFill)
            drawPath(edge, if (blur != null) FrostedEdge else GlassEdge, style = Stroke(hairline))
        }
    }
}

private fun Size.roundUp() = IntSize(ceil(width).toInt(), ceil(height).toInt())

/** Insets every side by [by], keeping the corners concentric. */
private fun RoundRect.deflated(by: Float) = RoundRect(
    left + by, top + by, right - by, bottom - by,
    topLeftCornerRadius.x - by, topLeftCornerRadius.y - by,
)
