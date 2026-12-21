package media.conduit.mobile

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.onFocusedBoundsChanged
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.LocalFocusManager
import kotlin.math.abs

/** Plain holder: only gesture code reads these, so changes must not recompose. */
private class KeyboardDismissState {
    var root: LayoutCoordinates? = null
    var focused: LayoutCoordinates? = null
}

/**
 * Clears focus, which closes the keyboard, when a touch taps or drags outside the focused field or scrolls
 * the list under it. Touches are only observed, so whatever was tapped still responds.
 *
 * The app root applies it once. A dialog or sheet with a text field needs it too, because it draws outside the
 * root layout; pass it as the dialog content's modifier so it picks up that window's focus manager.
 * Does nothing on Android TV, which moves focus with a D-pad.
 */
internal fun Modifier.dismissKeyboardOnOutsideTouch(): Modifier = composed {
    if (LocalTvPresentation.current != null) return@composed this
    val focusManager = LocalFocusManager.current
    val state = remember { KeyboardDismissState() }
    onPlaced { state.root = it }
        .onFocusedBoundsChanged { state.focused = it }
        .pointerInput(focusManager) {
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                val field = state.focused?.takeIf { it.isAttached } ?: return@awaitEachGesture
                val startedInField = state.root?.localBoundingBoxOf(field)?.contains(down.position) ?: return@awaitEachGesture
                while (true) {
                    // Final runs after the touched control, so a tap that focused another field has already moved focus.
                    val change = awaitPointerEvent(PointerEventPass.Final).changes.firstOrNull { it.id == down.id }
                    if (change == null || state.focused !== field) return@awaitEachGesture
                    val drag = change.position - down.position
                    val dragged = drag.getDistance() > viewConfiguration.touchSlop
                    val dismiss = if (startedInField) {
                        // A vertical drag is the list scrolling, unless a long press made it a text selection.
                        dragged && change.isConsumed && abs(drag.y) > abs(drag.x) &&
                            change.uptimeMillis - down.uptimeMillis < viewConfiguration.longPressTimeoutMillis
                    } else {
                        dragged || !change.pressed
                    }
                    if (dismiss) focusManager.clearFocus()
                    if (dismiss || !change.pressed) return@awaitEachGesture
                }
            }
        }
}
