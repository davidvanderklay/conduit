package media.conduit.mobile.downloads

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalMinimumInteractiveComponentSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import media.conduit.mobile.PageGutter
import media.conduit.mobile.PlatformBackHandler
import media.conduit.mobile.ProfileHeader
import media.conduit.mobile.SettingsTitleStyle
import media.conduit.mobile.account.StreamSource
import media.conduit.mobile.account.playbackSourceForStream
import media.conduit.mobile.rememberAllowed

@Composable
internal fun DownloadsScreen(
    active: Boolean,
    onBack: () -> Unit,
    onBackCancelled: () -> Unit,
    onOpenTitle: (Download) -> Unit,
    modifier: Modifier = Modifier,
) {
    val profile = LocalDownloads.current ?: return
    val downloads = profile.downloads
    val all by downloads.items.collectAsState()
    val savedBytes by downloads.savedBytes.collectAsState()
    val transfers by downloads.active.collectAsState()
    var removing by remember { mutableStateOf<Download?>(null) }
    val own = all.filter(profile::belongsHere)
    val allowed = rememberAllowed(own, Download::rated)
    val (finished, pending) = allowed.items.partition { it.state == DownloadState.Done }
    val items = pending + finished.sortedWith(compareBy({ it.name.lowercase() }, { it.season ?: 0 }, { it.episode ?: 0 }))

    PlatformBackHandler(enabled = active, onBack = onBack, onBackCancelled = onBackCancelled, interactiveBack = true)
    Column(modifier.fillMaxSize()) {
        ProfileHeader("Downloads", onBack)
        if (items.isEmpty()) {
            Box(Modifier.fillMaxSize().padding(32.dp), contentAlignment = Alignment.Center) {
                Text(
                    if (own.isEmpty()) "Nothing downloaded yet. Tap the download icon next to a source to save it for offline viewing."
                    else allowed.notice,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
            }
        } else {
            LazyColumn(contentPadding = PaddingValues(bottom = 112.dp)) {
                item(key = "storage") {
                    val used = items.sumOf { savedBytes[it.id] ?: 0L }
                    Text(
                        "${formatBytes(used)} used · ${formatBytes(downloads.freeBytes)} free",
                        Modifier.padding(horizontal = PageGutter, vertical = 4.dp),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
                items(items, key = Download::id) { download ->
                    DownloadRow(
                        download = download,
                        poster = downloads.posterUrl(download),
                        savedBytes = savedBytes[download.id] ?: 0L,
                        transferring = download.id in transfers,
                        idle = transfers.isEmpty(),
                        onOpen = { if (download.state == DownloadState.Done) profile.play(download) else onOpenTitle(download) },
                        onPause = { downloads.pause(download.id) },
                        onResume = { downloads.resume(download.id) },
                        onRemove = { removing = download },
                    )
                }
            }
        }
    }
    removing?.let { download ->
        AlertDialog(
            containerColor = Color.Black,
            onDismissRequest = { removing = null },
            title = { Text("Remove download?") },
            text = { Text(listOfNotNull(download.name, download.episodeLabel).joinToString("\n")) },
            confirmButton = {
                TextButton(onClick = { downloads.remove(download.id); removing = null }) {
                    Text("Remove", color = MaterialTheme.colorScheme.error)
                }
            },
            dismissButton = { TextButton(onClick = { removing = null }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun DownloadRow(
    download: Download,
    poster: String?,
    savedBytes: Long,
    transferring: Boolean,
    idle: Boolean,
    onOpen: () -> Unit,
    onPause: () -> Unit,
    onResume: () -> Unit,
    onRemove: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onOpen).padding(start = PageGutter, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        AsyncImage(
            poster,
            null,
            Modifier.size(width = 44.dp, height = 66.dp).clip(RoundedCornerShape(8.dp)).background(MaterialTheme.colorScheme.surfaceContainer),
            contentScale = ContentScale.Crop,
        )
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Text(download.name, style = SettingsTitleStyle, maxLines = 1, overflow = TextOverflow.Ellipsis)
            download.episodeLabel?.let {
                Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Text(
                downloadStatus(download, savedBytes, transferring, idle),
                color = if (download.state == DownloadState.Failed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
            val total = download.totalBytes
            if (download.state != DownloadState.Done && total != null && total > 0) {
                Box(Modifier.padding(top = 3.dp).fillMaxWidth().height(3.dp).clip(RoundedCornerShape(2.dp)).background(Color.White.copy(alpha = .16f))) {
                    Box(Modifier.fillMaxWidth((savedBytes.toFloat() / total).coerceIn(0f, 1f)).fillMaxHeight().background(MaterialTheme.colorScheme.primary))
                }
            }
        }
        when (download.state) {
            DownloadState.Queued -> RowAction(Icons.Rounded.Pause, "Pause", onPause)
            DownloadState.Paused -> RowAction(Icons.Rounded.PlayArrow, "Resume", onResume)
            DownloadState.Failed -> RowAction(Icons.Rounded.Refresh, "Try again", onResume)
            DownloadState.Done -> Unit
        }
        if (download.state == DownloadState.Done) RowAction(Icons.Outlined.Delete, "Delete", onRemove)
        else RowAction(Icons.Rounded.Close, "Cancel", onRemove)
    }
}

@Composable
private fun RowAction(icon: ImageVector, label: String, onClick: () -> Unit) {
    IconButton(onClick = onClick) { Icon(icon, label, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(22.dp)) }
}

internal fun downloadStatus(download: Download, savedBytes: Long, transferring: Boolean, idle: Boolean): String {
    val amount = download.totalBytes?.let { "${formatBytes(savedBytes)} of ${formatBytes(it)}" } ?: formatBytes(savedBytes)
    return when (download.state) {
        DownloadState.Done -> formatBytes(savedBytes)
        DownloadState.Failed -> download.error ?: "Download failed"
        DownloadState.Paused -> if (download.canResume) "Paused · $amount" else "Paused · this source starts over when resumed"
        DownloadState.Queued -> when {
            !transferring -> if (idle) "Waiting for a connection" else "Waiting"
            download.canResume || savedBytes == 0L -> amount
            else -> "$amount · can't be paused without starting over"
        }
    }
}

internal fun formatBytes(bytes: Long): String {
    val units = listOf("KB", "MB", "GB", "TB")
    var value = bytes / 1000.0
    var unit = 0
    while (value >= 999.5 && unit < units.lastIndex) {
        value /= 1000
        unit += 1
    }
    val tenths = kotlin.math.round(value * 10).toLong()
    return if (unit < 2 || tenths % 10 == 0L) "${kotlin.math.round(value).toLong()} ${units[unit]}" else "${tenths / 10}.${tenths % 10} ${units[unit]}"
}

/** What the active profile already saved or is saving for this video. */
@Composable
internal fun rememberSavedDownload(mediaId: String, videoId: String): Download? {
    val profile = LocalDownloads.current ?: return null
    val items by profile.downloads.items.collectAsState()
    return profile.find(items, mediaId, videoId)
}

/** Everything the active profile saved or is saving, and may see. */
@Composable
internal fun rememberProfileDownloads(): List<Download> {
    val profile = LocalDownloads.current ?: return emptyList()
    val items by profile.downloads.items.collectAsState()
    return rememberAllowed(items.filter(profile::belongsHere), Download::rated).items
}

/** The way into Downloads from the library, there once something has been saved. */
@Composable
internal fun LibraryDownloadsRow(items: List<Download>, modifier: Modifier = Modifier) {
    val profile = LocalDownloads.current ?: return
    if (items.isEmpty()) return
    val savedBytes by profile.downloads.savedBytes.collectAsState()
    DownloadLinkRow(
        "Downloads",
        "${items.size} ${if (items.size == 1) "video" else "videos"} · ${formatBytes(items.sumOf { savedBytes[it.id] ?: 0L })}",
        Icons.Rounded.ChevronRight,
        modifier,
        profile.openScreen,
    )
}

/** On the page that lists sources: what is already saved for this video. */
@Composable
internal fun SavedDownloadRow(download: Download, modifier: Modifier = Modifier) {
    val profile = LocalDownloads.current ?: return
    val savedBytes by profile.downloads.savedBytes.collectAsState()
    val transfers by profile.downloads.active.collectAsState()
    val done = download.state == DownloadState.Done
    DownloadLinkRow(
        if (done) "Play download" else "In downloads",
        downloadStatus(download, savedBytes[download.id] ?: 0L, download.id in transfers, transfers.isEmpty()),
        if (done) Icons.Rounded.PlayArrow else Icons.Rounded.ChevronRight,
        modifier,
    ) { if (done) profile.play(download) else profile.openScreen() }
}

@Composable
private fun DownloadLinkRow(title: String, detail: String, icon: ImageVector, modifier: Modifier, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        modifier = modifier.fillMaxWidth(),
        color = Color.White.copy(alpha = .05f),
        shape = RoundedCornerShape(12.dp),
    ) {
        Row(Modifier.heightIn(min = 52.dp).padding(horizontal = 14.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(title, fontWeight = FontWeight.SemiBold)
                Text(detail, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
            }
            Icon(icon, null)
        }
    }
}

/** The download button on a source, for sources that can be saved while nothing is saved for this video yet. */
@Composable
internal fun SourceDownloadButton(source: StreamSource, onDownload: (StreamSource) -> Unit) {
    // The touch area still reaches 48 dp, without making the card taller.
    CompositionLocalProvider(LocalMinimumInteractiveComponentSize provides 0.dp) {
        IconButton(onClick = { onDownload(source) }, modifier = Modifier.size(32.dp)) {
            Icon(Icons.Outlined.Download, "Download", tint = MaterialTheme.colorScheme.onSurface, modifier = Modifier.size(22.dp))
        }
    }
}

/** Where the download button was, once the video is being saved from this source. */
@Composable
internal fun SourceDownloadProgress(download: Download, source: StreamSource, onDownload: ((StreamSource) -> Unit)?) {
    val profile = LocalDownloads.current ?: return
    val savedBytes by profile.downloads.savedBytes.collectAsState()
    val transfers by profile.downloads.active.collectAsState()
    val saved = savedBytes[download.id] ?: 0L
    val total = download.totalBytes?.takeIf { it > 0 }
    val part = total?.let { (saved.toFloat() / it).coerceIn(0f, 1f) } ?: 0f
    val failed = download.state == DownloadState.Failed
    val color = if (failed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
    val action = when (download.state) {
        DownloadState.Done -> "Play download"
        DownloadState.Failed -> "Try again"
        DownloadState.Queued -> "Pause"
        DownloadState.Paused -> "Resume"
    }
    Row(
        Modifier.heightIn(min = 32.dp).clip(RoundedCornerShape(8.dp)).clickable(onClickLabel = action) {
            when (download.state) {
                DownloadState.Done -> profile.play(download)
                // A new link starts over, the same one continues.
                DownloadState.Failed -> if (download.url == source.stream.url) profile.downloads.resume(download.id) else onDownload?.invoke(source)
                DownloadState.Queued -> profile.downloads.pause(download.id)
                DownloadState.Paused -> profile.downloads.resume(download.id)
            }
        }.padding(horizontal = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            when (download.state) {
                DownloadState.Done -> "Downloaded"
                DownloadState.Failed -> "Failed"
                DownloadState.Paused -> "Paused"
                DownloadState.Queued -> when {
                    download.id !in transfers -> "Waiting"
                    total == null && saved > 0 -> formatBytes(saved)
                    else -> "${(part * 100).toInt()}%"
                }
            },
            color = color,
            style = MaterialTheme.typography.labelLarge,
        )
        when (download.state) {
            DownloadState.Done -> Icon(Icons.Rounded.CheckCircle, null, tint = color, modifier = Modifier.size(20.dp))
            DownloadState.Failed -> Icon(Icons.Rounded.Refresh, null, tint = color, modifier = Modifier.size(20.dp))
            DownloadState.Queued, DownloadState.Paused -> CircularProgressIndicator(
                progress = { part }, color = color, trackColor = Color.White.copy(alpha = .16f), strokeWidth = 2.5.dp, modifier = Modifier.size(18.dp),
            )
        }
    }
}

/** The listed source [download] was made from. Links can change between lookups, so the source's own key counts too. */
internal fun savedSource(download: Download, sources: List<StreamSource>): StreamSource? {
    val sameAddon = sources.filter { it.addonId == download.source.addonId }
    return sameAddon.firstOrNull { it.stream.url == download.url }
        ?: sameAddon.firstOrNull { playbackSourceForStream(it.addonId, it.stream).sourceKey == download.source.sourceKey }
}

/** Signing out deletes the account's downloads, so it asks first when there are any. */
@Composable
internal fun confirmSignOut(account: String, signOut: () -> Unit): () -> Unit {
    val downloads = rememberDownloads()
    var asking by remember { mutableStateOf(false) }
    if (asking) AlertDialog(
        containerColor = Color.Black,
        onDismissRequest = { asking = false },
        title = { Text("Sign out?") },
        text = { Text("Videos this account downloaded will be deleted from this device.") },
        confirmButton = { TextButton(onClick = { asking = false; signOut() }) { Text("Sign out") } },
        dismissButton = { TextButton(onClick = { asking = false }) { Text("Cancel") } },
    )
    return { if (downloads?.items?.value.orEmpty().any { it.account == account }) asking = true else signOut() }
}
