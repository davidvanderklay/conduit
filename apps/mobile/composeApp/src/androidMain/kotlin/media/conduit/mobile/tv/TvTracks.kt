package media.conduit.mobile.tv

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import media.conduit.mobile.LocalInitialFocus
import media.conduit.mobile.initialFocus
import media.conduit.mobile.requestFocusWhenReady

/** One audio or subtitle track, from whichever engine is playing. */
internal class TvTrack(
    val key: String,
    val languageKey: String,
    val languageName: String,
    val name: String,
    val detail: String? = null,
    val selected: Boolean,
    val supported: Boolean = true,
    val onSelect: () -> Unit,
)

/** The right-side drawer every player panel uses, so the video stays in view. */
@Composable
internal fun BoxScope.TvDrawer(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier
            .align(Alignment.CenterEnd)
            .fillMaxHeight()
            .width(400.dp)
            .background(Color(0xF509090B))
            .padding(horizontal = 16.dp, vertical = TvSpacing.Edge)
            .then(modifier),
        verticalArrangement = Arrangement.spacedBy(8.dp),
        content = content,
    )
}

@Composable
private fun TvDrawerTitle(text: String) {
    Text(text, color = Color.White, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(start = 8.dp))
}

@Composable
internal fun BoxScope.TvAudioDrawer(tracks: List<TvTrack>, onDismiss: () -> Unit) = TvDrawer {
    TvDrawerTitle("Audio")
    if (tracks.isEmpty()) Text("Loading audio tracks…", color = TvColors.Muted, modifier = Modifier.padding(8.dp))
    TvTrackList(tracks) { track -> track.onSelect(); onDismiss() }
}

/** Languages across the top, that language's subtitles below, and [style] on its own page. */
@Composable
internal fun BoxScope.TvSubtitleDrawer(tracks: List<TvTrack>, preferredLanguage: String?, onOff: () -> Unit, style: @Composable () -> Unit) {
    var styleOpen by remember { mutableStateOf(false) }
    val pageStart = LocalInitialFocus.current
    var pageChanged by remember { mutableStateOf(false) }
    // The button that switched pages is gone afterwards.
    LaunchedEffect(styleOpen) { if (pageChanged) pageStart?.requestFocusWhenReady() }
    BackHandler(enabled = styleOpen) { styleOpen = false }
    TvDrawer {
        if (styleOpen) {
            TvDrawerTitle("Subtitle style and timing")
            style()
            return@TvDrawer
        }
        TvDrawerTitle("Subtitles")
        val languages = remember(tracks) {
            tracks.groupBy(TvTrack::languageKey).toList().sortedWith(
                compareBy({ it.first != preferredLanguage }, { it.first == "und" }, { it.second.first().languageName }),
            )
        }
        val selected = tracks.firstOrNull(TvTrack::selected)
        val shown = languages.firstOrNull { it.first == selected?.languageKey }?.second.orEmpty()
        val open = remember { FocusRequester() }
        // Up from the list goes to the open language, not to whichever one is nearest.
        LazyRow(Modifier.focusRestorer(open).focusGroup(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            item {
                TvChip(
                    "Off",
                    selected = selected == null,
                    onClick = onOff,
                    modifier = Modifier.initialFocus(selected == null).then(if (selected == null) Modifier.focusRequester(open) else Modifier),
                )
            }
            items(languages, key = { it.first }) { (key, choices) ->
                TvChip(
                    "${choices.first().languageName}  ${choices.size}",
                    selected = key == selected?.languageKey,
                    onClick = { (choices.firstOrNull(TvTrack::supported) ?: choices.first()).onSelect() },
                    modifier = if (key == selected?.languageKey) Modifier.focusRequester(open) else Modifier,
                )
            }
        }
        Box(Modifier.weight(1f)) {
            when {
                tracks.isEmpty() -> Text("No subtitles found for this video.", color = TvColors.Muted, modifier = Modifier.padding(8.dp))
                selected == null -> Text("Choose a language to turn subtitles on.", color = TvColors.Muted, modifier = Modifier.padding(8.dp))
                else -> TvTrackList(numberRepeatedNames(shown)) { it.onSelect() }
            }
        }
        TvButton("Style and timing", onClick = { pageChanged = true; styleOpen = true }, modifier = Modifier.fillMaxWidth())
    }
}

/** An add-on often returns several files for a language under one name, so those are numbered to tell them apart. */
internal fun numberRepeatedNames(tracks: List<TvTrack>): List<TvTrack> {
    val counts = tracks.groupingBy(TvTrack::name).eachCount()
    val seen = mutableMapOf<String, Int>()
    return tracks.map { track ->
        if (counts.getValue(track.name) == 1) return@map track
        val number = seen.merge(track.name, 1, Int::plus)
        with(track) { TvTrack(key, languageKey, languageName, "$name  ·  $number", detail, selected, supported, onSelect) }
    }
}

@Composable
private fun TvTrackList(tracks: List<TvTrack>, onSelect: (TvTrack) -> Unit) {
    LazyColumn(
        state = rememberLazyListState(tracks.indexOfFirst(TvTrack::selected).coerceAtLeast(0)),
        verticalArrangement = Arrangement.spacedBy(4.dp),
        contentPadding = PaddingValues(bottom = 8.dp),
    ) {
        items(tracks, key = TvTrack::key) { track ->
            TvFocusable(
                onClick = { onSelect(track) },
                enabled = track.supported,
                modifier = Modifier.fillMaxWidth().initialFocus(track.selected),
            ) {
                Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        val ink = if (track.supported) Color.White else TvColors.Dim
                        Text(track.name, color = ink, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        (if (track.supported) track.detail else "Not playable on this device")?.takeIf(String::isNotBlank)?.let {
                            Text(it, color = TvColors.Muted, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    if (track.selected) Icon(Icons.Rounded.Check, "Selected", tint = TvColors.Amber, modifier = Modifier.size(20.dp))
                }
            }
        }
    }
}
