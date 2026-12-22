package media.conduit.mobile

import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp

/**
 * Filled pill search field used by the catalog top bar and settings search. It is Material's field decoration
 * with no vertical content padding, so the text stays centered at [mainTopBarHeight], where the stock 56dp
 * OutlinedTextField would clip it. Size it through [modifier]. [shortPlaceholder] replaces a hint that does not fit,
 * and [quietColor] is for the hint and icons.
 */
@Composable
internal fun PillSearchField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    shortPlaceholder: String = placeholder,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainer,
    quietColor: Color = MaterialTheme.colorScheme.onSurfaceVariant,
) {
    val interaction = remember { MutableInteractionSource() }
    val colors = OutlinedTextFieldDefaults.colors(
        focusedContainerColor = containerColor,
        unfocusedContainerColor = containerColor,
        focusedBorderColor = Color.Transparent,
        unfocusedBorderColor = Color.Transparent,
        focusedPlaceholderColor = quietColor,
        unfocusedPlaceholderColor = quietColor,
        focusedLeadingIconColor = quietColor,
        unfocusedLeadingIconColor = quietColor,
        focusedTrailingIconColor = quietColor,
        unfocusedTrailingIconColor = quietColor,
    )
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = modifier,
        singleLine = true,
        textStyle = MaterialTheme.typography.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface),
        cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
        interactionSource = interaction,
        decorationBox = { innerTextField ->
            OutlinedTextFieldDefaults.DecorationBox(
                value = value,
                innerTextField = innerTextField,
                enabled = true,
                singleLine = true,
                visualTransformation = VisualTransformation.None,
                interactionSource = interaction,
                // The hint is a step quieter than an entered query.
                placeholder = {
                    val style = MaterialTheme.typography.bodyMedium
                    val measurer = rememberTextMeasurer(cacheSize = 1)
                    BoxWithConstraints {
                        val fits = measurer.measure(placeholder, style, maxLines = 1).size.width <= constraints.maxWidth
                        Text(if (fits) placeholder else shortPlaceholder, maxLines = 1, style = style)
                    }
                },
                // Nudged 2dp so the glyph lines up with the 16dp-inset row icons in settings cards below.
                leadingIcon = { Icon(Icons.Rounded.Search, null, Modifier.offset(x = 2.dp).size(20.dp)) },
                trailingIcon = if (value.isNotBlank()) {{
                    IconButton(onClick = { onValueChange("") }) { Icon(Icons.Rounded.Close, "Clear", Modifier.size(20.dp)) }
                }} else null,
                colors = colors,
                contentPadding = OutlinedTextFieldDefaults.contentPadding(top = 0.dp, bottom = 0.dp),
                container = {
                    OutlinedTextFieldDefaults.Container(
                        enabled = true,
                        isError = false,
                        interactionSource = interaction,
                        colors = colors,
                        shape = RoundedCornerShape(24.dp),
                    )
                },
            )
        },
    )
}
