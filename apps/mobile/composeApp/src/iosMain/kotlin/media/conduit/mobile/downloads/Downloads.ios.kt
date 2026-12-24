package media.conduit.mobile.downloads

import androidx.compose.runtime.Composable

/** Not available on iOS yet, so nothing offers it there. */
@Composable
actual fun rememberDownloads(): Downloads? = null

@Composable
internal actual fun rememberDownloadPermission(): () -> Unit = {}
