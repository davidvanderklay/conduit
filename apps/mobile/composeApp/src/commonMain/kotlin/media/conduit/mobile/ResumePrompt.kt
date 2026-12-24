package media.conduit.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import coil3.compose.LocalPlatformContext
import coil3.request.CachePolicy
import coil3.request.ImageRequest
import media.conduit.mobile.account.VideoItem

/** What the resume prompt shows about a title. [artwork] is in order of preference. */
internal class ResumeTitle(
    val name: String,
    val video: VideoItem?,
    val durationMs: Long,
    val artwork: List<String>,
)

/** Asks where to start. The resume button has the focus first, so a TV remote can answer. */
@Composable
internal fun PlaybackResumeDialog(
    positionMs: Long,
    onResume: () -> Unit,
    onRestart: () -> Unit,
    onDismiss: () -> Unit,
    title: ResumeTitle? = null,
) {
    val focus = remember { FocusRequester() }
    // The iOS edge swipe would otherwise reach the player under the prompt, which closes on Back.
    CompositionLocalProvider(LocalPlatformBackEnabled provides true) { PlatformBackHandler(onBack = onDismiss) }
    // On a phone on its side the picture goes next to the text.
    val short = with(LocalDensity.current) { LocalWindowInfo.current.containerSize.height.toDp() } < 480.dp
    val artwork = title?.artwork.orEmpty()
    var failed by remember(artwork) { mutableIntStateOf(0) }
    val picture = artwork.getOrNull(failed)
    DialogFrame("Resume playback?", onDismiss, maxWidth = if (short && picture != null) 640.dp else 400.dp) {
        val body = @Composable { modifier: Modifier ->
            Column(modifier.padding(20.dp)) {
                Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
                    ResumeDetails(title, positionMs)
                }
                ConduitButton(
                    DialogAction("Resume", icon = Icons.Rounded.PlayArrow, onClick = onResume),
                    Modifier.padding(top = 20.dp).fillMaxWidth().focusRequester(focus),
                    main = true,
                )
                DialogButtons(Modifier.padding(top = 8.dp), stackLargeText = !short) { button ->
                    ConduitButton(DialogAction("Start over", onClick = onRestart), button)
                    ConduitButton(DialogAction("Cancel", onClick = onDismiss), button)
                }
            }
        }
        when {
            picture == null -> body(Modifier)
            short -> Row(Modifier.height(IntrinsicSize.Min)) {
                ResumeArtwork(picture, Modifier.weight(.8f).fillMaxHeight(), beside = true) { failed += 1 }
                body(Modifier.weight(1f))
            }
            else -> Column {
                ResumeArtwork(picture, Modifier.fillMaxWidth().aspectRatio(16f / 9f), beside = false) { failed += 1 }
                body(Modifier.weight(1f, fill = false))
            }
        }
    }
    LaunchedEffect(Unit) {
        withFrameNanos { }
        focus.requestFocus()
    }
}

/** A picture the app already has. It never downloads one, so the prompt is there at once. */
@Composable
private fun ResumeArtwork(url: String, modifier: Modifier, beside: Boolean, onMissing: () -> Unit) {
    val context = LocalPlatformContext.current
    val background = MaterialTheme.colorScheme.background
    val fade = arrayOf(.55f to Color.Transparent, 1f to background)
    Box(modifier) {
        AsyncImage(
            model = remember(url, context) { ImageRequest.Builder(context).data(url).networkCachePolicy(CachePolicy.DISABLED).build() },
            contentDescription = null,
            contentScale = ContentScale.Crop,
            onError = { onMissing() },
            modifier = Modifier.fillMaxSize(),
        )
        Box(Modifier.fillMaxSize().background(if (beside) Brush.horizontalGradient(*fade) else Brush.verticalGradient(*fade)))
    }
}

@Composable
private fun ResumeDetails(title: ResumeTitle?, positionMs: Long) {
    Text(
        title?.name ?: "Resume playback?",
        Modifier.semantics { heading() },
        style = ShelfTitleStyle.copy(fontWeight = FontWeight.Bold),
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
    )
    title?.video?.let { video ->
        val number = video.season?.let { season -> "S$season E${video.episode ?: 0}" }
        val name = (video.title ?: video.name)?.takeIf(String::isNotBlank)
        listOfNotNull(number, name).joinToString(" · ").takeIf(String::isNotEmpty)?.let {
            Text(it, Modifier.padding(top = 2.dp), color = SoftText, style = MaterialTheme.typography.bodyMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
    val duration = title?.durationMs?.takeIf { it > positionMs }
    if (duration != null) {
        // The labels below say the same.
        ConduitProgress({ positionMs.toFloat() / duration }, Modifier.padding(top = 16.dp).clearAndSetSemantics { })
    }
    Row(Modifier.padding(top = 8.dp).fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
        Text("${playedTimeLabel(positionMs)} in", style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium)
        if (duration != null) remainingTimeLabel(positionMs, duration)?.let { Text(it, color = SoftText, style = MaterialTheme.typography.bodySmall) }
    }
}

/** "42 min" or "1h 12m", and "0:42" in the first minute. */
internal fun playedTimeLabel(positionMs: Long): String {
    val minutes = positionMs / 60_000L
    return when {
        minutes < 1 -> resumePositionLabel(positionMs) ?: "0:00"
        minutes < 60 -> "$minutes min"
        minutes % 60 == 0L -> "${minutes / 60}h"
        else -> "${minutes / 60}h ${minutes % 60}m"
    }
}
