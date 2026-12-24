package media.conduit.mobile.downloads

import com.sun.net.httpserver.HttpExchange
import com.sun.net.httpserver.HttpServer
import java.io.File
import java.net.InetSocketAddress
import java.nio.file.Files
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlin.random.Random
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertTrue
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import media.conduit.mobile.account.PlaybackSource
import okhttp3.OkHttpClient

/** Real requests against a local server. */
class FileTransferTest {
    private val video = Random(1).nextBytes(600_000)
    private val folder = Files.createTempDirectory("downloads").toFile()
    private val file = File(folder, "video")
    private val requests = mutableListOf<Map<String, String?>>()
    private var free = Long.MAX_VALUE / 2
    private var respond: (HttpExchange) -> Unit = { it.sendVideo(video) }
    private val workers = Executors.newCachedThreadPool()
    private val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0).apply {
        executor = workers
        createContext("/") { exchange ->
            requests += listOf("Range", "If-Range", "Authorization").associateWith { exchange.requestHeaders.getFirst(it) }
            exchange.use { respond(it) }
        }
        start()
    }
    private var download = Download(
        id = "id", account = "account", profileId = "profile", mediaType = "movie", mediaId = "movie", videoId = "movie",
        name = "Movie", source = PlaybackSource("addon", "key", "url"),
        url = "http://127.0.0.1:${server.address.port}/movie.mp4", headers = mapOf("Authorization" to "secret"),
    )

    @AfterTest
    fun stop() {
        server.stop(0)
        workers.shutdownNow()
        folder.deleteRecursively()
    }

    private fun run() = runBlocking {
        withTimeout(20_000) {
            FileTransfer(OkHttpClient.Builder().readTimeout(5, TimeUnit.SECONDS).build()) { free }.run(
                download, file,
                onDetails = { total, etag, canResume -> download = download.copy(totalBytes = total, etag = etag, canResume = canResume) },
                onBytes = {},
            )
        }
    }

    @Test
    fun aDroppedConnectionContinuesWhereItStopped() {
        respond = { it.sendVideo(video, stopAfter = 200_000, etag = "\"one\"") }
        assertEquals(TransferResult.Interrupted, run())
        val saved = file.length()
        assertTrue(saved in 1 until video.size)
        assertEquals(video.size.toLong(), download.totalBytes)

        respond = { it.sendVideo(video, etag = "\"one\"") }
        assertEquals(TransferResult.Complete, run())
        assertContentEquals(video, file.readBytes())
        assertEquals("bytes=$saved-", requests.last()["Range"])
        assertEquals("\"one\"", requests.last()["If-Range"])
        assertTrue(requests.all { it["Authorization"] == "secret" })
    }

    @Test
    fun aRenewedLinkToTheSameFileContinues() {
        file.writeBytes(video.copyOf(100_000))
        download = download.copy(totalBytes = video.size.toLong())
        assertEquals(TransferResult.Complete, run())
        assertContentEquals(video, file.readBytes())
        assertEquals(listOf("bytes=100000-"), requests.map { it["Range"] })
    }

    @Test
    fun aDifferentFileStartsOver() {
        file.writeBytes(ByteArray(100_000))
        download = download.copy(totalBytes = 999_999)
        assertEquals(TransferResult.Complete, run())
        assertContentEquals(video, file.readBytes())
        assertEquals(listOf("bytes=100000-", "bytes=0-"), requests.map { it["Range"] })
    }

    @Test
    fun aServerWithoutRangesStartsOverAndSaysSo() {
        file.writeBytes(ByteArray(100_000))
        download = download.copy(totalBytes = video.size.toLong())
        respond = { it.sendResponseHeaders(200, video.size.toLong()); it.responseBody.write(video) }
        assertEquals(TransferResult.Complete, run())
        assertContentEquals(video, file.readBytes())
        assertFalse(download.canResume)
    }

    @Test
    fun anExpiredLinkKeepsWhatWasSaved() {
        file.writeBytes(video.copyOf(100_000))
        download = download.copy(totalBytes = video.size.toLong())
        for (code in listOf(401, 403, 404, 410)) {
            respond = { it.sendResponseHeaders(code, -1) }
            assertTrue("expired" in assertIs<TransferResult.Failed>(run()).message)
        }
        assertEquals(100_000, file.length())
    }

    @Test
    fun aBusyServerIsTriedAgain() {
        for (code in listOf(429, 503)) {
            respond = { it.sendResponseHeaders(code, -1) }
            assertEquals(TransferResult.Interrupted, run())
        }
    }

    @Test
    fun playlistsAndWebPagesAreNotSaved() {
        for (body in listOf("#EXTM3U\n#EXTINF:4,\none.ts", "<html>Sign in</html>")) {
            respond = { it.sendResponseHeaders(200, body.length.toLong()); it.responseBody.write(body.toByteArray()) }
            assertIs<TransferResult.Failed>(run())
            assertFalse(file.exists())
        }
    }

    @Test
    fun lowStorageStopsBeforeDownloading() {
        free = 1_000_000
        assertTrue("Not enough storage" in assertIs<TransferResult.Failed>(run()).message)
        assertFalse(file.exists())
    }

    @Test
    fun pausingClosesAStalledConnectionAtOnce() = runBlocking {
        respond = { exchange ->
            exchange.responseHeaders.add("Content-Range", "bytes 0-${video.size - 1}/${video.size}")
            exchange.sendResponseHeaders(206, video.size.toLong())
            exchange.responseBody.write(video, 0, 50_000)
            exchange.responseBody.flush()
            Thread.sleep(10_000)
        }
        val job = launch(Dispatchers.IO) {
            FileTransfer(OkHttpClient()) { free }.run(download, file, { _, _, _ -> }, {})
        }
        withTimeout(5_000) { while (file.length() == 0L) delay(20) }
        withTimeout(2_000) { job.cancelAndJoin() }
        assertTrue(file.length() > 0)
    }

    private fun HttpExchange.sendVideo(bytes: ByteArray, stopAfter: Int = bytes.size, etag: String? = null) {
        val start = requestHeaders.getFirst("Range").removePrefix("bytes=").removeSuffix("-").toInt()
        etag?.let { responseHeaders.add("ETag", it) }
        responseHeaders.add("Content-Range", "bytes $start-${bytes.size - 1}/${bytes.size}")
        sendResponseHeaders(206, (bytes.size - start).toLong())
        responseBody.write(bytes, start, minOf(stopAfter, bytes.size - start))
        responseBody.flush()
    }
}
