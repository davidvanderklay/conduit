package media.conduit.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import media.conduit.mobile.foundation.AccentColor

@Composable
internal fun AccentColorRow(selected: AccentColor, onSelect: (AccentColor) -> Unit) {
    Row(Modifier.fillMaxWidth().heightIn(min = 52.dp), verticalAlignment = Alignment.CenterVertically) {
        Text("Accent color", style = SettingsTitleStyle, modifier = Modifier.weight(1f))
        // Each target is wider than its circle, so shift the last circle to the edge the other rows end on.
        Row(Modifier.offset(x = 8.dp).selectableGroup()) {
            AccentColor.entries.forEach { accent ->
                Box(
                    Modifier.size(width = 40.dp, height = 48.dp).clip(CircleShape)
                        .selectable(accent == selected, role = Role.RadioButton) { onSelect(accent) }
                        .semantics { contentDescription = accent.label },
                    contentAlignment = Alignment.Center,
                ) {
                    Box(Modifier.size(24.dp).background(accent.color, CircleShape), contentAlignment = Alignment.Center) {
                        if (accent == selected) Icon(Icons.Rounded.Check, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onPrimary)
                    }
                }
            }
        }
    }
}
