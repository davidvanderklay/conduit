package media.conduit.mobile.account

import io.ktor.client.plugins.timeout
import io.ktor.client.request.HttpRequestBuilder
import io.ktor.http.Url
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit

/**
 * How many requests one Home load sends to a host at once. OkHttp runs five per host and iOS opens four HTTP/1.1
 * connections. Ktor counts the wait for either as part of the request's timeout, so no more than that are sent.
 */
internal const val HOME_REQUESTS_PER_HOST = 4

/**
 * Lets the requests of one Home load take turns. Each host has its own turns, so a slow add-on only holds up itself.
 * Take a turn for a single request, never around another turn.
 */
internal class HomeRequests {
    private val lock = Mutex()
    private val hosts = mutableMapOf<String, Semaphore>()

    suspend fun turnsFor(url: String): Semaphore {
        val host = Url(url).host
        return lock.withLock { hosts.getOrPut(host) { Semaphore(HOME_REQUESTS_PER_HOST) } }
    }
}

/** Sends [request] once its host has a turn, or right away outside Home. */
internal suspend fun <T> HomeRequests?.turn(url: String, request: suspend () -> T): T =
    if (this == null) request() else turnsFor(url).withPermit { request() }

/** Add-ons can take a while to put a catalog together. */
internal fun HttpRequestBuilder.homeCatalogTimeout() = timeout {
    connectTimeoutMillis = 15_000
    requestTimeoutMillis = 30_000
    // An add-on sends nothing while it works, so a shorter limit here would end the request first.
    socketTimeoutMillis = 30_000
}
