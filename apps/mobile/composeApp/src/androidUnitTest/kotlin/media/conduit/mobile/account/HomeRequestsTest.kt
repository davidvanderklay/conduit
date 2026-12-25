package media.conduit.mobile.account

import com.sun.net.httpserver.HttpServer
import io.ktor.client.plugins.HttpRequestTimeoutException
import io.ktor.client.plugins.timeout
import io.ktor.client.request.get
import java.net.InetSocketAddress
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking

class HomeRequestsTest {
    /** Why Home limits its own requests: OkHttp sends five to a host, and the others time out while they wait. */
    @Test
    fun theTimeoutOfARequestRunsWhileOkHttpHoldsItBack() {
        val arrived = AtomicInteger()
        val answer = CountDownLatch(1)
        val workers = Executors.newCachedThreadPool()
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0).apply {
            executor = workers
            createContext("/") { exchange ->
                arrived.incrementAndGet()
                answer.await()
                exchange.close()
            }
            start()
        }
        val client = createPlatformHttpClient()
        try {
            val url = "http://127.0.0.1:${server.address.port}/"
            val (failures, sent) = runBlocking {
                val requests = List(12) {
                    async { runCatching { client.get(url) { timeout { requestTimeoutMillis = 1_000 } } }.exceptionOrNull() }
                }
                while (arrived.get() < 5) delay(10)
                // Counted before the first timeout, which would make room for more.
                delay(100)
                val sent = arrived.get()
                requests.awaitAll() to sent
            }
            assertTrue(failures.all { it is HttpRequestTimeoutException }, failures.toString())
            assertEquals(5, sent)
            assertTrue(HOME_REQUESTS_PER_HOST <= sent)
        } finally {
            answer.countDown()
            client.close()
            server.stop(0)
            workers.shutdownNow()
        }
    }
}
