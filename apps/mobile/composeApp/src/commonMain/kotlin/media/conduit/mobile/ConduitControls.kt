package media.conduit.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** What a button says and does. */
internal class DialogAction(
    val label: String,
    val enabled: Boolean = true,
    val destructive: Boolean = false,
    val icon: ImageVector? = null,
    val busy: Boolean = false,
    val onClick: () -> Unit,
)

/** Secondary text that is read, not skimmed. */
internal val SoftText = Color(0xFFD4D4D8)

/**
 * The [main] button of a page or dialog has the accent color. One that removes something is red. A [small] one sits beside other content.
 * A [quiet] one is gray even if its text is red.
 */
@Composable
internal fun ConduitButton(action: DialogAction, modifier: Modifier = Modifier, main: Boolean = false, small: Boolean = false, quiet: Boolean = false, minHeight: Dp = if (small) 36.dp else 48.dp) {
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(12.dp)
    val (container, text) = when {
        action.destructive -> (if (quiet) Color.White.copy(alpha = .12f) else colors.error.copy(alpha = .16f)) to colors.error
        main -> colors.primary to colors.onPrimary
        else -> Color.White.copy(alpha = .12f) to colors.onSurface
    }
    Button(
        onClick = action.onClick,
        modifier = modifier.focusRing(shape).heightIn(min = minHeight),
        enabled = action.enabled && !action.busy,
        shape = shape,
        colors = ButtonDefaults.buttonColors(
            containerColor = container,
            contentColor = text,
            disabledContainerColor = Color.White.copy(alpha = .06f),
            disabledContentColor = colors.onSurface.copy(alpha = .38f),
        ),
        contentPadding = if (small) PaddingValues(horizontal = 12.dp, vertical = 6.dp) else PaddingValues(horizontal = 16.dp, vertical = 8.dp),
    ) {
        if (action.busy) return@Button LoadingIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
        action.icon?.let {
            Icon(it, null, Modifier.size(20.dp))
            Spacer(Modifier.width(6.dp))
        }
        Text(action.label, style = if (small) CreditTextStyle else MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
    }
}

/** One of a few choices in a row. The picked one has the accent color. */
@Composable
internal fun ConduitChip(label: String, selected: Boolean, modifier: Modifier = Modifier, enabled: Boolean = true, leading: (@Composable () -> Unit)? = null, onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(12.dp)
    Row(
        modifier.focusRing(shape).clip(shape)
            .background(if (selected) colors.primary.copy(alpha = .16f) else Color.White.copy(alpha = .12f))
            .selectable(selected, enabled = enabled, role = Role.RadioButton, onClick = onClick)
            .alpha(if (enabled) 1f else .38f)
            .heightIn(min = 44.dp).padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        leading?.invoke()
        Text(label, color = if (selected) colors.primary else colors.onSurface, style = CreditTextStyle, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** How far something has played: one plain bar, without Material's gap and end dot. */
@Composable
internal fun ConduitProgress(progress: () -> Float, modifier: Modifier = Modifier, height: Dp = 4.dp, trackAlpha: Float = .22f) =
    LinearProgressIndicator(
        progress = progress,
        modifier = modifier.fillMaxWidth().height(height),
        color = MaterialTheme.colorScheme.primary,
        trackColor = Color.White.copy(alpha = trackAlpha),
        gapSize = 0.dp,
        drawStopIndicator = {},
    )

/** The sign-in fields' gray on a page, and still visible on a settings card, which has that gray itself. */
private val FieldFill = Color.White.copy(alpha = .065f)

/** The solid text field of the sign-in screen, with its [label] inside. */
@Composable
internal fun ConduitField(
    value: String,
    onValueChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    placeholder: String? = null,
    showLabel: Boolean = true,
    note: String? = null,
    isError: Boolean = false,
    contentType: ContentType? = null,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
    trailing: (@Composable () -> Unit)? = null,
) = TextField(
    value, onValueChange,
    modifier.semantics {
        if (!showLabel) contentDescription = label
        // What password managers fill in.
        contentType?.let { this.contentType = it }
    },
    label = if (showLabel) { { Text(label) } } else null,
    placeholder = placeholder?.let { { Text(it, maxLines = 1) } },
    supportingText = note?.let { { Text(it) } },
    isError = isError,
    singleLine = true,
    shape = RoundedCornerShape(12.dp),
    visualTransformation = visualTransformation,
    keyboardOptions = keyboardOptions,
    keyboardActions = keyboardActions,
    trailingIcon = trailing,
    colors = conduitFilledFieldColors().copy(
        focusedContainerColor = FieldFill,
        unfocusedContainerColor = FieldFill,
        errorContainerColor = FieldFill,
        errorIndicatorColor = Color.Transparent,
    ),
)
