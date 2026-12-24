package media.conduit.mobile

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

/** A small window over the page: a title, a [message] or [content], and up to two buttons of the same size. */
@Composable
internal fun ConduitDialog(
    title: String,
    onDismiss: () -> Unit,
    message: String? = null,
    confirm: DialogAction? = null,
    cancel: DialogAction? = DialogAction("Cancel", onClick = onDismiss),
    content: (@Composable ColumnScope.() -> Unit)? = null,
) {
    DialogFrame(title, onDismiss) {
        Column(Modifier.padding(20.dp)) {
            Text(title, Modifier.semantics { heading() }, style = ShelfTitleStyle)
            message?.let {
                Text(it, Modifier.padding(top = 8.dp), color = SoftText, style = MaterialTheme.typography.bodyMedium)
            }
            // Long lists scroll here, so the buttons stay in view.
            content?.let { Column(Modifier.weight(1f, fill = false).padding(top = 12.dp), content = it) }
            if (confirm != null || cancel != null) {
                DialogButtons(Modifier.padding(top = 20.dp)) { button ->
                    cancel?.let { ConduitButton(it, button) }
                    confirm?.let { ConduitButton(it, button, main = true) }
                }
            }
        }
    }
}

/** The window itself, never wider than [maxWidth] or taller than the screen. */
@Composable
internal fun DialogFrame(
    label: String,
    onDismiss: () -> Unit,
    maxWidth: Dp = 400.dp,
    content: @Composable () -> Unit,
) {
    val window = LocalWindowInfo.current.containerSize
    val (width, height) = with(LocalDensity.current) { window.width.toDp() to window.height.toDp() }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        // Sized rather than padded, because a press on padding would count as inside.
        Surface(
            Modifier.dismissKeyboardOnOutsideTouch().width(minOf(width - 48.dp, maxWidth)).heightIn(max = height - 48.dp).semantics { paneTitle = label },
            shape = RoundedCornerShape(16.dp),
            color = MaterialTheme.colorScheme.background,
            contentColor = MaterialTheme.colorScheme.onSurface,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            content = content,
        )
    }
}

/** Buttons that share the width, or go below each other when the text is large. */
@Composable
internal fun DialogButtons(modifier: Modifier = Modifier, stackLargeText: Boolean = true, buttons: @Composable (Modifier) -> Unit) {
    if (stackLargeText && LocalDensity.current.fontScale > 1.3f) {
        Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) { buttons(Modifier.fillMaxWidth()) }
    } else {
        Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) { buttons(Modifier.weight(1f)) }
    }
}

/** One of several options, with a check on the [selected] one. [outlined] for a short choice between big options. */
@Composable
internal fun DialogChoice(label: String, selected: Boolean, detail: String? = null, outlined: Boolean = false, onClick: () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    val accent = MaterialTheme.colorScheme.primary
    Row(
        Modifier.fillMaxWidth().focusRing(shape).clip(shape)
            .background(if (selected) accent.copy(alpha = .12f) else Color.Transparent)
            .then(if (outlined) Modifier.border(1.dp, if (selected) accent.copy(alpha = .6f) else MaterialTheme.colorScheme.outlineVariant, shape) else Modifier)
            .selectable(selected, role = Role.RadioButton, onClick = onClick)
            .heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(label, style = SettingsTitleStyle)
            detail?.let { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall) }
        }
        if (selected) Icon(Icons.Rounded.Check, null, Modifier.size(20.dp), tint = accent)
    }
}
