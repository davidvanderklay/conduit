package media.conduit.mobile.downloads

import kotlin.coroutines.resume
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeSource
import kotlinx.cinterop.BetaInteropApi
import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.addressOf
import kotlinx.cinterop.convert
import kotlinx.cinterop.usePinned
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import platform.Foundation.NSData
import platform.Foundation.NSDate
import platform.Foundation.NSError
import platform.Foundation.NSFileHandle
import platform.Foundation.NSHTTPURLResponse
import platform.Foundation.NSMutableURLRequest
import platform.Foundation.NSOperationQueue
import platform.Foundation.NSURL
import platform.Foundation.NSURLErrorAppTransportSecurityRequiresSecureConnection
import platform.Foundation.NSURLErrorBackgroundTaskCancelledReasonKey
import platform.Foundation.NSURLErrorBadURL
import platform.Foundation.NSURLErrorCancelledReasonUserForceQuitApplication
import platform.Foundation.NSURLErrorDomain
import platform.Foundation.NSURLErrorTimedOut
import platform.Foundation.NSURLErrorUnsupportedURL
import platform.Foundation.NSURLSession
import platform.Foundation.NSURLSessionConfiguration
import platform.Foundation.NSURLSessionDownloadDelegateProtocol
import platform.Foundation.NSURLSessionDownloadTask
import platform.Foundation.NSURLSessionDownloadTaskResumeData
import platform.Foundation.NSURLSessionTask
import platform.Foundation.base64EncodedStringWithOptions
import platform.Foundation.closeFile
import platform.Foundation.create
import platform.Foundation.dataTaskWithRequest
import platform.Foundation.downloadTaskWithRequest
import platform.Foundation.dateWithTimeIntervalSinceNow
import platform.Foundation.fileHandleForReadingAtPath
import platform.Foundation.readDataOfLength
import platform.Foundation.setHTTPMethod
import platform.Foundation.setValue
import platform.UIKit.UIApplication
import platform.UIKit.UIBackgroundTaskInvalid
import platform.darwin.NSObject
import platform.posix.memcpy

private const val ReportEveryMs = 500L
private const val MaxTransferSeconds = 24 * 60 * 60.0
private const val MaxSmallFileBytes = 5 * 1024 * 1024
private val ClosedByViewer = NSURLErrorCancelledReasonUserForceQuitApplication.toString()

/**
 * Hands queued downloads to iOS, which transfers them itself while the app is suspended or was closed by the
 * system. Everything here runs on [queue], one step at a time.
 */
@OptIn(ExperimentalForeignApi::class, BetaInteropApi::class)
internal class IosTransfers(
    private val downloads: Downloads,
    private val files: DownloadFiles,
    configuration: NSURLSessionConfiguration,
    private val onEventsHandled: () -> Unit,
) : NSObject(), NSURLSessionDownloadDelegateProtocol {
    private val queue = NSOperationQueue().apply { maxConcurrentOperationCount = 1 }
    private val tasks = mutableMapOf<String, NSURLSessionDownloadTask>()
    /** Every transfer this run of the app started or heard of. */
    private val known = mutableSetOf<ULong>()
    private val stopping = mutableSetOf<String>()
    private val finishing = mutableSetOf<String>()
    private val problems = mutableMapOf<ULong, String>()
    /** The resume data of every partial file iOS keeps for a stopped download. */
    private val partials = downloads.items.value.mapNotNull { item -> item.resumeData?.let { item.id to it } }.toMap().toMutableMap()
    /** Downloads whose size is being asked for. */
    private val sizing = mutableSetOf<String>()
    private val reportedAt = mutableMapOf<String, TimeSource.Monotonic.ValueTimeMark>()
    private var restored = false
    private val application = UIApplication.sharedApplication

    private val session = NSURLSession.sessionWithConfiguration(
        configuration.apply {
            HTTPMaximumConnectionsPerHost = 1
            // iOS keeps trying a silent source by itself for this long.
            timeoutIntervalForResource = MaxTransferSeconds
        }, delegate = this, delegateQueue = queue,
    )

    init {
        session.getAllTasksWithCompletionHandler { found ->
            queue.addOperationWithBlock {
                found.orEmpty().filterIsInstance<NSURLSessionDownloadTask>().forEach(::adopt)
                restored = true
                followList()
            }
        }
        downloads.scope.launch {
            downloads.items.map { items -> items.associate { it.id to it.state } }.distinctUntilChanged()
                .collect { queue.addOperationWithBlock(::followList) }
        }
    }

    /** Starts what is queued and stops what no longer is. */
    private fun followList() {
        if (!restored) return
        tasks.toMap().forEach { (id, task) ->
            val download = downloads.find(id)
            if (download == null) forget(id).also { task.cancel() }
            else if (download.state != DownloadState.Queued) stop(id, task)
        }
        partials.filter { (id, data) -> downloads.find(id)?.resumeData != data }.forEach { (id, data) ->
            partials -= id
            discard(data)
        }
        downloads.items.value.filter { it.state == DownloadState.Queued && it.id !in tasks && it.id !in finishing && it.id !in sizing }
            .forEach { if (it.resumeData == null && it.attempts == 0 && files.savedBytes(it.id) == 0L) askSize(it) else begin(it) }
    }

    /** iOS deletes a partial file with the transfer it belongs to. */
    private fun discard(resumeData: String) {
        NSData.create(base64EncodedString = resumeData, options = 0u)?.let { session.downloadTaskWithResumeData(it).cancel() }
    }

    /**
     * iOS writes the file without telling a suspended app, so whether it fits is settled before iOS gets it. A server
     * that doesn't say is left to the check on the first bytes.
     */
    private fun askSize(download: Download) {
        val url = NSURL.URLWithString(download.url) ?: return fail(download.id, DownloadProblem.NotAFile)
        sizing += download.id
        whileAwake {
            val size = withTimeoutOrNull(10.seconds) {
                suspendCancellableCoroutine { waiting ->
                    val head = request(url, download.headers).apply { setHTTPMethod("HEAD") }
                    val task = NSURLSession.sharedSession.dataTaskWithRequest(head) { _, response, _ ->
                        waiting.resume((response as? NSHTTPURLResponse)?.takeIf { it.statusCode in 200L..299L }?.expectedContentLength?.takeIf { it > 0 })
                    }
                    waiting.invokeOnCancellation { task.cancel() }
                    task.resume()
                }
            }
            queue.addOperationWithBlock {
                sizing -= download.id
                val current = downloads.find(download.id)
                // It may have been removed, paused or renewed meanwhile.
                if (current == null || current.state != DownloadState.Queued || current.url != download.url) return@addOperationWithBlock followList()
                downloads.update(download.id) { it.copy(totalBytes = size) }
                begin(current.copy(totalBytes = size))
            }
        }
    }

    /** What the device lacks to hold [id] next to everything else iOS is transferring. */
    private fun missingBytes(id: String): Long {
        val unwritten = (tasks.keys + id).sumOf { other ->
            val total = downloads.find(other)?.totalBytes ?: 0
            (total - (downloads.savedBytes.value[other] ?: 0)).coerceAtLeast(0)
        }
        return unwritten + ReservedBytes - files.freeBytes()
    }

    private fun begin(download: Download) {
        if (files.savedBytes(download.id) > 0) return finish(download.id)
        val partial = download.resumeData?.let { NSData.create(base64EncodedString = it, options = 0u) }
        if (partial == null) downloads.saved(download.id, 0)
        val missing = missingBytes(download.id)
        if (download.totalBytes != null && missing > 0) return fail(download.id, DownloadProblem.notEnoughStorage(missing))
        val task = if (partial != null) session.downloadTaskWithResumeData(partial) else {
            val url = NSURL.URLWithString(download.url) ?: return fail(download.id, DownloadProblem.NotAFile)
            session.downloadTaskWithRequest(request(url, download.headers))
        }
        task.taskDescription = download.id
        if (download.attempts > 0) task.earliestBeginDate = NSDate.dateWithTimeIntervalSinceNow((1 shl download.attempts).toDouble())
        tasks[download.id] = task
        partials -= download.id
        known += task.taskIdentifier
        // iOS has it now, and hands back new data if this transfer stops too.
        downloads.update(download.id) { it.copy(resumeData = null, receivedBytes = if (partial == null) 0 else it.receivedBytes) }
        task.resume()
    }

    private fun stop(id: String, task: NSURLSessionDownloadTask) {
        if (!stopping.add(id)) return
        task.cancelByProducingResumeData { data ->
            queue.addOperationWithBlock {
                // Otherwise it was complete before it could stop.
                if (tasks[id]?.taskIdentifier == task.taskIdentifier) {
                    keepPartial(id, data)
                    forget(id)
                } else if (data != null && downloads.find(id) == null) {
                    discard(data.base64EncodedStringWithOptions(0u))
                }
                followList()
            }
        }
    }

    /** Null [data] means the server can't continue a file, so the next try starts over. */
    private fun keepPartial(id: String, data: NSData?) {
        val received = if (data == null) 0 else downloads.savedBytes.value[id] ?: 0
        val resumeData = data?.base64EncodedStringWithOptions(0u)
        if (resumeData != null) partials[id] = resumeData
        downloads.update(id) { it.copy(resumeData = resumeData, receivedBytes = received) }
        downloads.saved(id, received)
    }

    private fun forget(id: String) {
        tasks -= id
        stopping -= id
        reportedAt -= id
        downloads.transferring(downloads.active.value - id)
    }

    private fun fail(id: String, message: String) {
        downloads.update(id) {
            if (it.state == DownloadState.Queued) it.copy(state = DownloadState.Failed, error = message, attempts = 0) else it
        }
    }

    /** A transfer that went on while the app was closed. */
    private fun adopt(task: NSURLSessionDownloadTask) {
        val id = task.taskDescription ?: return
        // Already reported on, and possibly over by now.
        if (!known.add(task.taskIdentifier)) return
        if (id in tasks) return task.cancel()
        tasks[id] = task
        if (task.countOfBytesReceived > 0) downloads.saved(id, task.countOfBytesReceived)
    }

    /**
     * The download [task] is the current transfer of. One from before the app was closed can be reported without
     * being listed first, and then takes over from a transfer that started in its place.
     */
    private fun idOf(task: NSURLSessionTask): String? {
        val id = task.taskDescription ?: return null
        if (known.add(task.taskIdentifier) && downloads.find(id).let { it != null && it.state != DownloadState.Done }) {
            tasks[id]?.cancel()
            forget(id)
            tasks[id] = task as NSURLSessionDownloadTask
        }
        return id.takeIf { tasks[it]?.taskIdentifier == task.taskIdentifier }
    }

    override fun URLSession(
        session: NSURLSession,
        downloadTask: NSURLSessionDownloadTask,
        didWriteData: Long,
        totalBytesWritten: Long,
        totalBytesExpectedToWrite: Long,
    ) {
        val id = idOf(downloadTask) ?: return
        val response = downloadTask.response as? NSHTTPURLResponse ?: return
        if (response.statusCode !in 200L..299L || id in stopping) return
        val first = id !in reportedAt
        if (!first && reportedAt.getValue(id).elapsedNow().inWholeMilliseconds < ReportEveryMs) return
        reportedAt[id] = TimeSource.Monotonic.markNow()
        downloads.transferring(downloads.active.value + id)
        downloads.saved(id, totalBytesWritten)
        val total = totalBytesExpectedToWrite.takeIf { it > 0 }
        if (first) {
            val validator = response.valueForHTTPHeaderField("ETag") ?: response.valueForHTTPHeaderField("Last-Modified")
            val ranges = response.statusCode == 206L || response.valueForHTTPHeaderField("Accept-Ranges")?.lowercase() == "bytes"
            downloads.update(id) { it.copy(totalBytes = total ?: it.totalBytes, canResume = ranges && validator != null) }
            val missing = missingBytes(id)
            if (missing > 0) fail(id, DownloadProblem.notEnoughStorage(missing))
        } else if (files.freeBytes() < ReservedBytes / 2) {
            fail(id, DownloadProblem.StorageFull)
        }
    }

    override fun URLSession(session: NSURLSession, downloadTask: NSURLSessionDownloadTask, didFinishDownloadingToURL: NSURL) {
        val id = idOf(downloadTask) ?: return
        if (downloads.find(id) == null) return
        val response = downloadTask.response as? NSHTTPURLResponse
        val status = response?.statusCode?.toInt() ?: 200
        val problem = when {
            status !in 200..299 -> DownloadProblem.refusal(status)
            isNotVideo(response?.MIMEType.orEmpty(), start(didFinishDownloadingToURL, PlaylistMark.length).decodeToString()) -> DownloadProblem.NotAFile
            isCutShort(response, files.size(didFinishDownloadingToURL.path.orEmpty())) -> DownloadProblem.StoppedResponding
            files.keep(id, didFinishDownloadingToURL) -> null
            else -> DownloadProblem.StorageFull
        }
        if (problem != null) problems[downloadTask.taskIdentifier] = problem
    }

    /** Whether [size] differs from what the server announced for the whole file. */
    private fun isCutShort(response: NSHTTPURLResponse?, size: Long): Boolean {
        if (response == null) return false
        // Only a continued file gets this, and its last part has to end where the whole file does.
        if (response.statusCode == 206L) return response.valueForHTTPHeaderField("Content-Range")?.substringAfterLast('/')?.toLongOrNull() != size
        return response.expectedContentLength.let { it > 0 && it != size }
    }

    /** Also follows a finished file, without an error. */
    override fun URLSession(session: NSURLSession, task: NSURLSessionTask, didCompleteWithError: NSError?) {
        val partial = didCompleteWithError?.userInfo?.get(NSURLSessionDownloadTaskResumeData) as? NSData
        val id = idOf(task) ?: return
        if (id in stopping && didCompleteWithError != null) {
            // It failed just before it could stop, and only this has the partial file. Otherwise stop() keeps it.
            if (partial == null) return
            keepPartial(id, partial)
            forget(id)
            return followList()
        }
        // A suspended app isn't told about progress.
        val received = maxOf(downloads.savedBytes.value[id] ?: 0, task.countOfBytesReceived)
        downloads.saved(id, received)
        val furthest = downloads.find(id)?.furthestBytes ?: 0
        forget(id)
        problems.remove(task.taskIdentifier)?.let { return fail(id, it) }
        if (didCompleteWithError == null) {
            if (files.savedBytes(id) > 0) return finish(id)
        } else {
            keepPartial(id, partial)
            val code = didCompleteWithError.code.takeIf { didCompleteWithError.domain == NSURLErrorDomain }
            if (code in setOf(NSURLErrorAppTransportSecurityRequiresSecureConnection, NSURLErrorUnsupportedURL, NSURLErrorBadURL)) {
                return fail(id, DownloadProblem.NotAFile)
            }
            if (files.freeBytes() < ReservedBytes / 2) return fail(id, DownloadProblem.StorageFull)
            // Closing the app from the app switcher stops its transfers, which says nothing about the source.
            if (didCompleteWithError.userInfo[NSURLErrorBackgroundTaskCancelledReasonKey]?.toString() == ClosedByViewer) return followList()
            if (code == NSURLErrorTimedOut && (partial == null || received <= furthest)) return fail(id, DownloadProblem.StoppedResponding)
        }
        val gotFurther = partial != null && received > furthest
        downloads.update(id) { it.copy(attempts = if (gotFurther) 1 else it.attempts + 1, furthestBytes = maxOf(received, furthest)) }
        if ((downloads.find(id)?.attempts ?: 0) > MaxTransferAttempts) fail(id, DownloadProblem.StoppedResponding) else followList()
    }

    override fun URLSessionDidFinishEventsForBackgroundURLSession(session: NSURLSession) {
        NSOperationQueue.mainQueue.addOperationWithBlock(onEventsHandled)
    }

    /** If iOS suspends or closes the app meanwhile, the complete video stays and this runs again later. */
    private fun finish(id: String) {
        if (!finishing.add(id)) return
        whileAwake {
            try {
                downloads.finish(id, files.savedBytes(id), ::fetch) { name, data -> files.write(id, name, data) }
            } finally {
                if (downloads.find(id) == null) files.deleteFiles(id)
                queue.addOperationWithBlock {
                    finishing -= id
                    followList()
                }
            }
        }
    }

    /** Asks iOS not to suspend the app until [work] is done. */
    private fun whileAwake(work: suspend () -> Unit) {
        var extraTime = UIBackgroundTaskInvalid
        fun giveBack() {
            if (extraTime != UIBackgroundTaskInvalid) application.endBackgroundTask(extraTime)
            extraTime = UIBackgroundTaskInvalid
        }
        extraTime = application.beginBackgroundTaskWithExpirationHandler(::giveBack)
        downloads.scope.launch {
            try {
                work()
            } finally {
                withContext(Dispatchers.Main) { giveBack() }
            }
        }
    }

    /** A poster or subtitle file. */
    private suspend fun fetch(url: String, headers: Map<String, String>): ByteArray? = withTimeoutOrNull(20.seconds) {
        suspendCancellableCoroutine { waiting ->
            val target = NSURL.URLWithString(url) ?: return@suspendCancellableCoroutine waiting.resume(null)
            val task = NSURLSession.sharedSession.downloadTaskWithRequest(request(target, headers)) { file, response, _ ->
                val found = (response as? NSHTTPURLResponse)?.statusCode in 200L..299L
                waiting.resume(file?.takeIf { found }?.let { start(it, MaxSmallFileBytes + 1) }?.takeIf { it.size in 1..MaxSmallFileBytes })
            }
            waiting.invokeOnCancellation { task.cancel() }
            task.resume()
        }
    }

    private fun request(url: NSURL, headers: Map<String, String>) = NSMutableURLRequest(uRL = url).apply {
        setValue("conduit Mobile", forHTTPHeaderField = "User-Agent")
        // The whole file, or with resume data the part iOS asks for.
        headers.filterKeys { !it.equals("Range", ignoreCase = true) }
            .forEach { (name, value) -> setValue(value, forHTTPHeaderField = name) }
        // So the announced size is the size of the file.
        setValue("identity", forHTTPHeaderField = "Accept-Encoding")
    }

    private fun start(file: NSURL, bytes: Int): ByteArray {
        val handle = file.path?.let { NSFileHandle.fileHandleForReadingAtPath(it) } ?: return ByteArray(0)
        return handle.readDataOfLength(bytes.convert()).toByteArray().also { handle.closeFile() }
    }

    private fun NSData.toByteArray() = ByteArray(length.toInt()).also { target ->
        if (target.isNotEmpty()) target.usePinned { memcpy(it.addressOf(0), bytes, length) }
    }
}
