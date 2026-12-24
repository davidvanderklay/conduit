package media.conduit.mobile.downloads

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.net.UnknownServiceException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response

internal sealed interface TransferResult {
    data object Complete : TransferResult
    /** Trying again later may work: the connection dropped or the server is busy. */
    data object Interrupted : TransferResult
    /** Only the viewer can fix this, so [message] says how. */
    data class Failed(val message: String) : TransferResult
}

/** Downloads one file over HTTP, continuing from the bytes [File] already has when the server allows it. */
internal class FileTransfer(
    private val client: OkHttpClient,
    private val freeBytes: () -> Long,
) {
    /** [onDetails] reports size, validator and whether the file can be continued; [onBytes] the size so far. */
    suspend fun run(
        download: Download,
        file: File,
        onDetails: (totalBytes: Long?, etag: String?, canResume: Boolean) -> Unit,
        onBytes: (Long) -> Unit,
    ): TransferResult = withContext(Dispatchers.IO) {
        try {
            // Without a known size there is no telling whether the rest belongs to the same file.
            if (download.totalBytes == null) file.delete()
            transfer(download, file, onDetails, onBytes) ?: run {
                file.delete()
                transfer(download.copy(totalBytes = null, etag = null), file, onDetails, onBytes)
            } ?: TransferResult.Failed(NotAFile)
        } catch (_: UnknownServiceException) {
            // Redirected to an unencrypted link, which Android blocks.
            TransferResult.Failed(NotAFile)
        } catch (cause: IOException) {
            // Cancelling closes the connection, which also ends up here.
            ensureActive()
            if (freeBytes() < ReservedBytes / 2) TransferResult.Failed(StorageFull) else TransferResult.Interrupted
        } catch (_: IllegalArgumentException) {
            TransferResult.Failed(NotAFile)
        }
    }

    /** Null when the server's file is not the one [file] is part of, so it has to start over. */
    private suspend fun transfer(
        download: Download,
        file: File,
        onDetails: (Long?, String?, Boolean) -> Unit,
        onBytes: (Long) -> Unit,
    ): TransferResult? = coroutineScope {
        val saved = file.length()
        if (saved > 0 && saved == download.totalBytes) return@coroutineScope TransferResult.Complete
        val request = Request.Builder().url(download.url)
            .header("User-Agent", "conduit Mobile")
            .apply { download.headers.forEach { (name, value) -> header(name, value) } }
            .header("Accept-Encoding", "identity")
            .header("Range", "bytes=$saved-")
            .apply { if (saved > 0) download.etag?.let { header("If-Range", it) } }
            .build()
        val call = client.newCall(request)
        val closer = launch(start = CoroutineStart.UNDISPATCHED) {
            try { awaitCancellation() } finally { call.cancel() }
        }
        try {
            call.execute().use { response -> receive(response, download, saved, file, onDetails, onBytes) }
        } finally {
            closer.cancel()
        }
    }

    private suspend fun receive(
        response: Response,
        download: Download,
        saved: Long,
        file: File,
        onDetails: (Long?, String?, Boolean) -> Unit,
        onBytes: (Long) -> Unit,
    ): TransferResult? {
        val body = response.body
        val total: Long?
        val start: Long
        when (response.code) {
            206 -> {
                val range = ContentRange.matchEntire(response.header("Content-Range").orEmpty().trim())
                start = range?.groupValues?.get(1)?.toLongOrNull() ?: return TransferResult.Failed(NotAFile)
                total = range.groupValues[2].toLongOrNull()
                if (start != saved || saved > 0 && total != download.totalBytes) return if (saved > 0) null else TransferResult.Failed(NotAFile)
            }
            200 -> {
                start = 0
                total = body.contentLength().takeIf { it >= 0 }
            }
            416 -> return if (saved > 0) null else TransferResult.Failed(NotAFile)
            401, 403, 404, 410 -> return TransferResult.Failed(LinkExpired)
            408, 425, 429, in 500..599 -> return TransferResult.Interrupted
            else -> return TransferResult.Failed("The source refused this download (error ${response.code}). Choose another source.")
        }
        val type = body.contentType()?.let { "${it.type}/${it.subtype}".lowercase() }.orEmpty()
        if (type == "text/html" || type == "application/json" || "mpegurl" in type || type == "application/dash+xml") {
            return TransferResult.Failed(NotAFile)
        }
        val source = body.source()
        if (start == 0L) {
            source.request(PlaylistMark.length.toLong())
            val head = source.buffer.snapshot(minOf(source.buffer.size, PlaylistMark.length.toLong()).toInt()).utf8()
            if (head == PlaylistMark || head.startsWith("<")) return TransferResult.Failed(NotAFile)
            file.delete()
        }
        // A strong validator only: a weak one does not promise the same bytes.
        val etag = response.header("ETag")?.takeUnless { it.startsWith("W/") }
        onDetails(total, etag, response.code == 206 && total != null)

        val missing = (total ?: 0) - start + ReservedBytes - freeBytes()
        if (missing > 0) return TransferResult.Failed("Not enough storage. Free up ${formatBytes(missing)}, then try again.")

        file.parentFile?.mkdirs()
        var written = start
        FileOutputStream(file, start > 0).use { output ->
            val buffer = ByteArray(BufferBytes)
            var reportedAt = 0L
            while (true) {
                val count = source.read(buffer)
                if (count < 0) break
                output.write(buffer, 0, count)
                written += count
                val now = System.nanoTime() / 1_000_000
                if (now - reportedAt >= ReportEveryMs) {
                    reportedAt = now
                    currentCoroutineContext().ensureActive()
                    onBytes(written)
                    if (freeBytes() < ReservedBytes / 2) return TransferResult.Failed(StorageFull)
                }
            }
            output.fd.sync()
        }
        onBytes(written)
        return if (written == 0L || total != null && written != total) TransferResult.Interrupted else TransferResult.Complete
    }

    private companion object {
        val ContentRange = Regex("""bytes (\d+)-\d*/(\d+|\*)""", RegexOption.IGNORE_CASE)
        const val PlaylistMark = "#EXTM3U"
        const val LinkExpired = "This link has expired. Choose a source again to continue."
        const val NotAFile = "This source can't be saved as a file. Choose another source."
        const val StorageFull = "Storage is full. Free up space, then try again."
        /** Kept free for the rest of the phone. */
        const val ReservedBytes = 200L * 1024 * 1024
        const val BufferBytes = 128 * 1024
        const val ReportEveryMs = 500L
    }
}
