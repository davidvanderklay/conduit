package media.conduit.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.media3.common.C
import media.conduit.mobile.foundation.SubtitleStyle
import media.conduit.mobile.tv.TvAudioDrawer
import media.conduit.mobile.tv.TvSubtitleDrawer
import media.conduit.mobile.tv.TvTrack

@Composable
internal fun BoxScope.MpvTrackPanel(
    view: ConduitMpvView,
    type: Int,
    revision: Int,
    preferredSubtitleLanguage: String,
    subtitleStyle: SubtitleStyle,
    onSubtitleStyleChanged: (SubtitleStyle) -> Unit,
    subtitleDelayMs: Long,
    onSubtitleDelayChanged: (Long) -> Unit,
    onSyncByEar: () -> Unit,
    onAutoSync: suspend () -> SubtitleAutoSyncResult,
    onSubtitleSelectionChanged: (String?, String?, String?, Boolean) -> Unit,
    onAudioSelected: (MpvTrack) -> Unit,
    onDismiss: () -> Unit,
) {
    val tracks = remember(view, type, revision) {
        view.tracks(if (type == C.TRACK_TYPE_AUDIO) "audio" else "sub")
    }
    if (LocalPlayerEngineBridge.current != null) {
        if (type == C.TRACK_TYPE_AUDIO) {
            TvAudioDrawer(
                tracks.map { track ->
                    track.asTvTrack(track.label.ifBlank { "Audio ${track.id}" }, track.audioDetail()) { view.selectAudio(track.id); onAudioSelected(track) }
                },
                onDismiss,
            )
        } else {
            TvSubtitleDrawer(
                tracks.map { track ->
                    val name = if (track.isEmbeddedSubtitle()) track.mpvVariantName() else track.label.substringAfter('·').trim().ifBlank { "Add-on subtitle" }
                    track.asTvTrack(name, null) {
                        view.selectSubtitle(track.id, track.selectionKey, true)
                        onSubtitleSelectionChanged(track.selectionKey, track.language, track.label, true)
                    }
                },
                preferredLanguage = devicePreferredLanguageCode(preferredSubtitleLanguage),
                onOff = {
                    view.selectSubtitle(null, null, false)
                    onSubtitleSelectionChanged(null, null, null, false)
                },
            ) {
                SubtitleStyleControls(
                    subtitleStyle, onSubtitleStyleChanged, Modifier.verticalScroll(rememberScrollState()), contentColor = Color.White,
                    delayMs = subtitleDelayMs, onDelayChange = onSubtitleDelayChanged, onSyncByEar = onSyncByEar, onAutoSync = onAutoSync,
                )
            }
        }
        return
    }
    if (type == C.TRACK_TYPE_AUDIO) {
        MpvAudioTrackPanel(
            tracks = tracks,
            onSelect = { track -> view.selectAudio(track.id); onAudioSelected(track) },
            onDismiss = onDismiss,
        )
    } else {
        MpvSubtitlePanel(
            tracks = tracks,
            preferredLanguage = preferredSubtitleLanguage,
            view = view,
            subtitleStyle = subtitleStyle,
            onSubtitleStyleChanged = onSubtitleStyleChanged,
            subtitleDelayMs = subtitleDelayMs,
            onSubtitleDelayChanged = onSubtitleDelayChanged,
            onSyncByEar = onSyncByEar,
            onAutoSync = onAutoSync,
            onSubtitleSelectionChanged = onSubtitleSelectionChanged,
            onDismiss = onDismiss,
        )
    }
}

@Composable
private fun BoxScope.MpvAudioTrackPanel(
    tracks: List<MpvTrack>,
    onSelect: (MpvTrack) -> Unit,
    onDismiss: () -> Unit,
) {
    Box(
        Modifier
            .matchParentSize()
            .background(Color.Black.copy(alpha = .32f))
            .onTap(onDismiss),
    )
    Surface(
        modifier = Modifier
            .align(Alignment.Center)
            .fillMaxWidth(.88f)
            .fillMaxHeight(.72f)
            .widthIn(max = 1_100.dp)
            .heightIn(max = 760.dp)
            .onTap {},
        color = Color(0xF21A1A1D),
        shape = RoundedCornerShape(22.dp),
        shadowElevation = 20.dp,
    ) {
        Column(Modifier.padding(18.dp)) {
            MpvPanelHeader(title = "Audio tracks", onDismiss = onDismiss)
            if (tracks.isEmpty()) {
                Text("Loading audio tracks…", color = Color.White.copy(alpha = .65f))
            } else {
                LazyColumn(
                    modifier = Modifier.padding(top = 14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(tracks, key = { "audio:${it.id}" }) { track ->
                        MpvAudioTrackRow(track = track, onClick = { onSelect(track); onDismiss() })
                    }
                }
            }
        }
    }
}

@Composable
private fun MpvAudioTrackRow(track: MpvTrack, onClick: () -> Unit) {
    val primary = track.label.ifBlank { "Audio ${track.id}" }
    val secondary = track.audioDetail()
    Surface(
        onClick = onClick,
        modifier = Modifier.focusRing(RoundedCornerShape(12.dp), Color.White).initialFocus(track.selected),
        color = if (track.selected) MaterialTheme.colorScheme.primary.copy(alpha = .18f) else Color.White.copy(alpha = .05f),
        shape = RoundedCornerShape(12.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(primary, color = Color.White, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (secondary.isNotBlank()) Text(secondary, color = Color.White.copy(alpha = .6f), style = MaterialTheme.typography.bodySmall)
            }
            if (track.selected) Icon(Icons.Rounded.Check, "Selected", tint = MaterialTheme.colorScheme.primary)
        }
    }
}

@Composable
private fun BoxScope.MpvSubtitlePanel(
    tracks: List<MpvTrack>,
    preferredLanguage: String,
    view: ConduitMpvView,
    subtitleStyle: SubtitleStyle,
    onSubtitleStyleChanged: (SubtitleStyle) -> Unit,
    subtitleDelayMs: Long,
    onSubtitleDelayChanged: (Long) -> Unit,
    onSyncByEar: () -> Unit,
    onAutoSync: suspend () -> SubtitleAutoSyncResult,
    onSubtitleSelectionChanged: (String?, String?, String?, Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    val orderedTracks = remember(tracks) {
        tracks.sortedWith(
            compareBy<MpvTrack> { if (it.isEmbeddedSubtitle()) 1 else 0 }
                .thenBy { it.label.lowercase() },
        )
    }
    val preferredKey = remember(preferredLanguage) { devicePreferredLanguageCode(preferredLanguage) ?: "und" }
    val languageGroups = remember(orderedTracks, preferredKey) {
        orderedTracks
            .groupBy { mpvSubtitleLanguageKey(it.language, it.label) }
            .toList()
            .sortedWith(
                compareBy<Pair<String, List<MpvTrack>>> { if (it.first == preferredKey) 0 else 1 }
                    .thenBy { if (it.first == "und") 1 else 0 }
                    .thenBy { it.second.first().mpvLanguageName() },
            )
    }
    val reportedSelectedId = tracks.firstOrNull { it.selected }?.id
    var selectedTrackId by remember(tracks) { mutableStateOf(reportedSelectedId) }
    var language by remember(tracks, preferredKey) {
        mutableStateOf(
            tracks.firstOrNull { it.id == reportedSelectedId }?.let { mpvSubtitleLanguageKey(it.language, it.label) }
                ?: languageGroups.firstOrNull()?.first
                ?: preferredKey,
        )
    }
    LaunchedEffect(reportedSelectedId) {
        selectedTrackId = reportedSelectedId
        tracks.firstOrNull { it.id == reportedSelectedId }?.let {
            language = mpvSubtitleLanguageKey(it.language, it.label)
        }
    }

    fun choose(track: MpvTrack) {
        language = mpvSubtitleLanguageKey(track.language, track.label)
        selectedTrackId = track.id
        view.selectSubtitle(track.id, track.selectionKey, true)
        onSubtitleSelectionChanged(track.selectionKey, track.language, track.label, true)
    }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val expanded = maxWidth >= 700.dp && maxHeight >= 500.dp
        if (expanded) {
            Box(
                Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = .52f))
                    .onTap(onDismiss),
            )
        }
        Surface(
            modifier = if (expanded) {
                Modifier
                    .align(Alignment.Center)
                    .fillMaxWidth(.9f)
                    .fillMaxHeight(.8f)
                    .widthIn(max = 1_100.dp)
                    .heightIn(max = 760.dp)
                    .onTap {}
            } else {
                Modifier.fillMaxSize()
            },
            color = Color(0xFA0D0C12),
            shape = if (expanded) RoundedCornerShape(24.dp) else RoundedCornerShape(0.dp),
            shadowElevation = if (expanded) 24.dp else 0.dp,
        ) {
            Column(Modifier.fillMaxSize().safeDrawingPadding().padding(12.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Text("Subtitles", color = Color.White, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold)
                    Spacer(Modifier.weight(1f))
                    IconButton(onClick = onDismiss, modifier = Modifier.focusRing(CircleShape, Color.White)) { Icon(Icons.Rounded.Close, "Close", tint = Color.White, modifier = Modifier.size(30.dp)) }
                }
                Row(
                    Modifier
                        .fillMaxWidth()
                        .weight(1f)
                        .padding(horizontal = 18.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.spacedBy(30.dp),
                ) {
                    Column(Modifier.weight(1f)) {
                        Text("Subtitle Languages", color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                        Spacer(Modifier.height(18.dp))
                        LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            item {
                                MpvTrackRow("Disabled", selectedTrackId == null) {
                                    selectedTrackId = null
                                    view.selectSubtitle(null, null, false)
                                    onSubtitleSelectionChanged(null, null, null, false)
                                }
                            }
                            languageGroups.forEach { (code, variants) ->
                                item(code) {
                                    MpvTrackRow(
                                        variants.first().mpvLanguageName(),
                                        selectedTrackId != null && language == code,
                                    ) { choose(variants.first()) }
                                }
                            }
                            if (languageGroups.isEmpty()) {
                                item { Text("Loading subtitles…", color = Color.White.copy(alpha = .65f)) }
                            }
                        }
                    }
                    Column(Modifier.weight(1f)) {
                        Text("Subtitle Variants", color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                        Spacer(Modifier.height(18.dp))
                        LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            orderedTracks.filter { mpvSubtitleLanguageKey(it.language, it.label) == language }.forEach { track ->
                                item(track.id) {
                                    MpvTrackRow(track.mpvVariantName(), selectedTrackId == track.id) { choose(track) }
                                }
                            }
                        }
                    }
                    Column(Modifier.weight(1f)) {
                        Text("Subtitle Settings", color = Color.White, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                        Spacer(Modifier.height(18.dp))
                        SubtitleStyleControls(
                            style = subtitleStyle,
                            onChange = onSubtitleStyleChanged,
                            modifier = Modifier.verticalScroll(rememberScrollState()),
                            contentColor = Color.White,
                            delayMs = subtitleDelayMs,
                            onDelayChange = onSubtitleDelayChanged,
                            onSyncByEar = onSyncByEar,
                            onAutoSync = onAutoSync,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun MpvPanelHeader(title: String, onDismiss: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(title, color = Color.White, style = MaterialTheme.typography.headlineSmall)
        Spacer(Modifier.weight(1f))
        IconButton(onClick = onDismiss, modifier = Modifier.focusRing(CircleShape, Color.White)) { Icon(Icons.Rounded.Close, "Close", tint = Color.White) }
    }
}

@Composable
private fun MpvTrackRow(label: String, selected: Boolean, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        modifier = Modifier.focusRing(RoundedCornerShape(12.dp), Color.White).initialFocus(selected),
        color = if (selected) MaterialTheme.colorScheme.primary.copy(alpha = .18f) else Color.White.copy(alpha = .05f),
        shape = RoundedCornerShape(12.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(label, color = Color.White, modifier = Modifier.weight(1f))
            if (selected) Icon(Icons.Rounded.Check, "Selected", tint = MaterialTheme.colorScheme.primary)
        }
    }
}

private fun MpvTrack.audioDetail(): String = listOfNotNull(
    language?.takeIf(String::isNotBlank)?.let { mpvLanguageName(mpvSubtitleLanguageKey(it, it)) },
    if (forced) "Forced" else null,
).joinToString(" · ")

private fun MpvTrack.asTvTrack(name: String, detail: String?, onSelect: () -> Unit) =
    TvTrack(id.toString(), mpvSubtitleLanguageKey(language, label), mpvLanguageName(), name, detail, selected, onSelect = onSelect)

private fun MpvTrack.isEmbeddedSubtitle(): Boolean = selectionKey?.startsWith("embedded:") == true

private fun MpvTrack.mpvLanguageName(): String = mpvLanguageName(mpvSubtitleLanguageKey(language, label))

private fun MpvTrack.mpvVariantName(): String {
    val title = label.ifBlank { "Subtitle $id" }
    return if (isEmbeddedSubtitle()) {
        val normalized = mpvSubtitleLanguageKey(null, title)
        if (normalized == mpvSubtitleLanguageKey(language, title)) "Embedded" else "$title · Embedded"
    } else {
        "$title · External"
    }
}

private fun mpvSubtitleLanguageKey(language: String?, label: String): String =
    trackLanguageCode(language, label) ?: "und"

private fun mpvLanguageName(key: String): String =
    languageName(key) ?: key.takeUnless { it == "und" }?.uppercase() ?: "Unknown language"
