package media.conduit.mobile.downloads

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.pm.ServiceInfo
import android.os.Build
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.io.File
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import media.conduit.mobile.R
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.OkHttpClient
import okhttp3.Request

/**
 * Transfers queued downloads one at a time. WorkManager stops it when the connection goes away and runs it
 * again when one is back, including after the app or the phone restarts.
 */
internal class DownloadWorker(context: Context, parameters: WorkerParameters) : CoroutineWorker(context, parameters) {
    private val downloads = AndroidDownloads.get(context)
    private val files = AndroidDownloads.files(context)
    private val notifications = context.getSystemService(NotificationManager::class.java)
    private val client = OkHttpClient.Builder()
        .connectTimeout(20, TimeUnit.SECONDS).readTimeout(30, TimeUnit.SECONDS).build()

    override suspend fun doWork(): Result {
        try {
            while (true) {
                val next = downloads.next() ?: return Result.success()
                downloads.transferring(next.id)
                showInForeground()
                coroutineScope {
                    val transfer = launch { transfer(next.id) }
                    val stopped = launch {
                        downloads.items.first { items -> items.none { it.id == next.id && it.state == DownloadState.Queued } }
                        transfer.cancel()
                    }
                    transfer.join()
                    stopped.cancel()
                }
                // Removed while its file was open.
                if (downloads.find(next.id) == null) files.deleteFiles(next.id)
            }
        } finally {
            downloads.transferring(null)
            notifications?.cancel(NotificationId)
        }
    }

    private suspend fun transfer(id: String) {
        val file = files.file(id, Downloads.VideoFile)
        val transfer = FileTransfer(client, files::freeBytes)
        var attempts = 0
        while (true) {
            val download = downloads.find(id) ?: return
            val before = file.length()
            val result = transfer.run(
                download,
                file,
                onDetails = { total, etag, canResume ->
                    downloads.update(id) { it.copy(totalBytes = total, etag = etag, canResume = canResume) }
                },
                onBytes = { bytes ->
                    downloads.saved(id, bytes)
                    notifications?.notify(NotificationId, notification(bytes, downloads.find(id)?.totalBytes))
                },
            )
            when (result) {
                TransferResult.Complete -> return finish(id, file.length())
                is TransferResult.Failed -> return fail(id, result.message)
                TransferResult.Interrupted -> {
                    // A connection that keeps dropping is fine while it gets further each time.
                    val gotFurther = file.length() > before && downloads.find(id)?.canResume == true
                    attempts = if (gotFurther) 1 else attempts + 1
                    if (attempts > MaxAttempts) return fail(id, "The source stopped responding. Try again, or choose another source.")
                    delay(1_000L shl attempts)
                }
            }
        }
    }

    private fun fail(id: String, message: String) =
        downloads.update(id) { if (it.state == DownloadState.Queued) it.copy(state = DownloadState.Failed, error = message) else it }

    private suspend fun finish(id: String, bytes: Long) {
        downloads.awaitSubtitles(id)
        val download = downloads.find(id) ?: return
        val (subtitles, poster) = coroutineScope {
            val poster = async {
                download.poster?.let { fetch(it, download) { data -> files.file(id, Downloads.PosterFile).writeBytes(data) } } != null
            }
            download.subtitles.mapIndexed { index, subtitle ->
                async {
                    fetch(subtitle.url, download) { data ->
                        val name = "subtitle-$index.${subtitleExtension(subtitle.url, data)}"
                        files.file(id, name).writeBytes(data)
                        subtitle.copy(url = name)
                    }
                }
            }.awaitAll().filterNotNull() to poster.await()
        }
        downloads.saved(id, bytes)
        downloads.update(id) {
            it.copy(state = DownloadState.Done, totalBytes = bytes, savedSubtitles = subtitles, posterSaved = poster, error = null)
        }
    }

    /** A poster or subtitle file. The video plays without them, so a failure only leaves this one out. */
    private suspend fun <T> fetch(url: String, download: Download, save: (ByteArray) -> T): T? = withContext(Dispatchers.IO) {
        try {
            val target = url.toHttpUrlOrNull() ?: return@withContext null
            val request = Request.Builder().url(target).header("User-Agent", "conduit Mobile")
            // The stream's headers may hold credentials, which only its own server should get.
            val origin = download.url.toHttpUrlOrNull()
            if (target.scheme == origin?.scheme && target.host == origin.host && target.port == origin.port) download.headers.forEach { (name, value) -> request.header(name, value) }
            smallFiles.newCall(request.build()).execute().use { response ->
                val source = response.body.source()
                if (!response.isSuccessful || source.request(MaxSmallFileBytes + 1)) null
                else source.buffer.readByteArray().takeIf { it.isNotEmpty() }?.let(save)
            }
        } catch (cause: CancellationException) {
            throw cause
        } catch (_: Exception) {
            null
        }
    }

    private val smallFiles = client.newBuilder().callTimeout(20, TimeUnit.SECONDS).build()

    private suspend fun showInForeground() {
        notifications?.createNotificationChannel(
            NotificationChannel(ChannelId, "Downloads", NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) },
        )
        try {
            setForeground(getForegroundInfo())
        } catch (cause: CancellationException) {
            throw cause
        } catch (_: IllegalStateException) {
            // Android refuses this when the app restarts in the background. The transfer still runs, in shorter turns.
        }
    }

    override suspend fun getForegroundInfo(): ForegroundInfo {
        val notification = notification(0, null)
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ForegroundInfo(NotificationId, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            ForegroundInfo(NotificationId, notification)
        }
    }

    /** Names no title: whoever picks up the phone may use another profile. */
    private fun notification(bytes: Long, total: Long?): Notification {
        val open = applicationContext.packageManager.getLaunchIntentForPackage(applicationContext.packageName)
        return Notification.Builder(applicationContext, ChannelId)
            .setSmallIcon(R.drawable.ic_notification_download)
            .setContentTitle("Downloading")
            .setContentText(if (total != null) "${formatBytes(bytes)} of ${formatBytes(total)}" else formatBytes(bytes))
            .setProgress(100, if (total != null && total > 0) (bytes * 100 / total).toInt() else 0, false)
            .setContentIntent(open?.let { PendingIntent.getActivity(applicationContext, 0, it, PendingIntent.FLAG_IMMUTABLE) })
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .build()
    }

    companion object {
        private const val WorkName = "downloads"
        private const val ChannelId = "conduit_downloads"
        private const val NotificationId = 0x4344
        private const val MaxAttempts = 5
        private const val MaxSmallFileBytes = 5L * 1024 * 1024

        fun start(context: Context) {
            val request = OneTimeWorkRequestBuilder<DownloadWorker>()
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .build()
            // Appending covers a worker that just found nothing left. A second run with nothing to do ends at once.
            WorkManager.getInstance(context).enqueueUniqueWork(WorkName, ExistingWorkPolicy.APPEND_OR_REPLACE, request)
        }
    }
}

/** Players pick the subtitle format by extension, which not every link has. */
internal fun subtitleExtension(url: String, data: ByteArray): String {
    val extension = url.substringBefore('?').substringBefore('#').substringAfterLast('/').substringAfterLast('.', "").lowercase()
    if (extension in setOf("srt", "vtt", "ass", "ssa", "ttml", "xml")) return extension
    val start = data.decodeToString(0, minOf(data.size, 64)).trimStart('\uFEFF', ' ', '\r', '\n')
    return when {
        start.startsWith("WEBVTT") -> "vtt"
        start.startsWith("[Script Info]") -> "ass"
        else -> "srt"
    }
}
